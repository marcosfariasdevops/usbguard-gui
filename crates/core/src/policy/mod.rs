//! Generating a policy from the connected devices, as `usbguard generate-policy` does (ADR 0004:
//! in Rust, from `listDevices`, never by running the CLI).
//!
//! The daemon already describes each device as a full rule (`allow id .. serial .. name .. hash ..
//! parent-hash .. via-port .. with-interface .. with-connect-type ..`), so [`rule_for`] rewrites that
//! rule instead of computing a hash:
//!
//! - the target is `allow` and a trailing comment is dropped;
//! - `parent-hash` is removed, so the rule still matches behind another hub or dock (upstream's
//!   `generate-policy` keeps it);
//! - `via-port` is kept or removed by [`ViaPort`]; by default it stays only for a device with no
//!   serial, because its hash alone is the same for every unit of that model (upstream's default).
//!   The daemon prints `serial ""` for such a device, which [`has_serial`] reads as no serial;
//! - `with-interface` is always kept, so a device that later shows an extra interface (a keyboard
//!   on a flash drive) no longer matches. Every other attribute is kept as the daemon sent it.
//!
//! [`generate`] does that for every connected device through a [`Daemon`]; [`generate_from`] is the
//! same over a device list. Rules that come out equal are listed once, so identical twins that are
//! not told apart by a port give one rule.

use crate::daemon::{Daemon, Device, DeviceHandle, Result};
use crate::rule::{AttributeKind, Rule, Target};

/// When a generated rule is tied to the port the device is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViaPort {
    /// Only for a device with no serial (upstream's default).
    #[default]
    WhenNoSerial,
    /// For every device (`generate-policy --with-ports`).
    Always,
    /// For none (`generate-policy --no-ports-sn`): a device with no serial then matches any unit of
    /// its model, in any port.
    Never,
}

/// What a generated rule lets in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    /// One unit: the rule has a serial that is not empty, which the hash covers.
    ThisUnit,
    /// A device with no serial, in this port only.
    ThisPort,
    /// A device with no serial and no port: any device of this model.
    AnyOfModel,
}

/// How to generate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub via_port: ViaPort,
}

/// A generated rule and the device(s) it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedRule {
    pub rule: Rule,
    pub scope: Scope,
    /// The devices that gave this rule, in the order they were listed.
    pub devices: Vec<DeviceHandle>,
}

/// Whether `rule` names a serial number: a `serial` attribute with a value that is not empty. The
/// daemon sets the serial of every device rule (`DevicePrivate::getDeviceRule`), so a device that
/// has none is listed with `serial ""`, and a rule made from it carries that too.
#[must_use]
pub fn has_serial(rule: &Rule) -> bool {
    rule.string_bytes(AttributeKind::Serial)
        .iter()
        .any(|serial| !serial.is_empty())
}

/// The rule that allows `device` the way `options` ask, and how wide it is.
#[must_use]
pub fn rule_for(device: &Device, options: Options) -> (Rule, Scope) {
    let mut rule = device.rule.clone();
    rule.set_target(Target::Allow);
    // why: clearing never fails, only a comment with a line break does
    let _ = rule.set_comment(None);
    rule.remove_attribute(AttributeKind::ParentHash);
    let has_serial = has_serial(&rule);
    let keep_port = match options.via_port {
        ViaPort::Always => true,
        ViaPort::WhenNoSerial => !has_serial,
        ViaPort::Never => false,
    };
    if !keep_port {
        rule.remove_attribute(AttributeKind::ViaPort);
    }
    let scope = if has_serial {
        Scope::ThisUnit
    } else if rule.attribute(AttributeKind::ViaPort).is_some() {
        Scope::ThisPort
    } else {
        Scope::AnyOfModel
    };
    (rule, scope)
}

/// A rule for each device, in the order given, equal rules once.
#[must_use]
pub fn generate_from(devices: &[Device], options: Options) -> Vec<GeneratedRule> {
    let mut out: Vec<GeneratedRule> = Vec::new();
    for device in devices {
        let (rule, scope) = rule_for(device, options);
        match out.iter_mut().find(|g| g.rule == rule) {
            Some(known) => known.devices.push(device.handle),
            None => out.push(GeneratedRule {
                rule,
                scope,
                devices: vec![device.handle],
            }),
        }
    }
    out
}

/// Lists the connected devices (by handle, so the result is stable) and generates their rules.
///
/// # Errors
/// What `list_devices` fails with.
pub async fn generate<D: Daemon>(daemon: &D, options: Options) -> Result<Vec<GeneratedRule>> {
    let mut devices =
        crate::daemon::readable(daemon.list_devices(&Rule::new(Target::Match)).await?)?;
    devices.sort_by_key(|d| d.handle);
    Ok(generate_from(&devices, options))
}

#[cfg(test)]
mod tests;
