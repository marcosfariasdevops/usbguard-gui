//! What the administrator configured in `usbguard-daemon.conf` (ADR 0014): the helper never sets a
//! parameter looser than this.

use std::path::Path;

use crate::daemon::{DeviceTarget, InsertedDevicePolicy, Parameter, ParameterName};

/// The file the upstream unit passes to the daemon (`-c %sysconfdir%/usbguard/usbguard-daemon.conf`).
pub const PATH: &str = "/etc/usbguard/usbguard-daemon.conf";

/// The two parameters as the daemon's configuration sets them at start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configured {
    pub implicit: DeviceTarget,
    pub inserted: InsertedDevicePolicy,
}

impl Configured {
    /// What a configuration that cannot be read counts as: the strictest values, so nothing looser
    /// is accepted.
    pub const STRICTEST: Self = Self {
        implicit: DeviceTarget::Reject,
        inserted: InsertedDevicePolicy::Reject,
    };

    /// What the daemon uses for a key the file does not set.
    pub const DEFAULT: Self = Self {
        implicit: DeviceTarget::Block,
        inserted: InsertedDevicePolicy::ApplyPolicy,
    };

    /// The configuration in `text`, or `None` when a known key has a value the daemon would not
    /// accept. Keys the file does not set keep the daemon's default; a key set twice takes its
    /// last value; other keys are not our business.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut found = Self::DEFAULT;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "ImplicitPolicyTarget" => {
                    let Parameter::ImplicitPolicyTarget(target) =
                        Parameter::parse(ParameterName::ImplicitPolicyTarget, value)?
                    else {
                        return None;
                    };
                    found.implicit = target;
                }
                "InsertedDevicePolicy" => {
                    found.inserted = InsertedDevicePolicy::from_keyword(value)?;
                }
                _ => {}
            }
        }
        Some(found)
    }

    /// The configuration in the file at `path`; [`Self::STRICTEST`] when it cannot be read or
    /// parsed.
    #[must_use]
    pub fn read(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| Self::parse(&text))
            .unwrap_or(Self::STRICTEST)
    }

    /// Whether `change` is no looser than what is configured.
    #[must_use]
    pub const fn permits(self, change: Parameter) -> bool {
        match change {
            Parameter::ImplicitPolicyTarget(target) => {
                target_rank(target) <= target_rank(self.implicit)
            }
            Parameter::InsertedDevicePolicy(policy) => {
                inserted_rank(policy) <= inserted_rank(self.inserted)
            }
        }
    }
}

/// Reject is the strictest, then block, then allow.
const fn target_rank(target: DeviceTarget) -> u8 {
    match target {
        DeviceTarget::Reject => 0,
        DeviceTarget::Block => 1,
        DeviceTarget::Allow => 2,
    }
}

/// Reject is the strictest, then block, then apply-policy (the rules decide), then keep.
const fn inserted_rank(policy: InsertedDevicePolicy) -> u8 {
    match policy {
        InsertedDevicePolicy::Reject => 0,
        InsertedDevicePolicy::Block => 1,
        InsertedDevicePolicy::ApplyPolicy => 2,
        InsertedDevicePolicy::Keep => 3,
    }
}

#[cfg(test)]
mod tests;
