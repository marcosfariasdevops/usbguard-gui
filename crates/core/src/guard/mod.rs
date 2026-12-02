//! The lock-out guard: which input devices would stop working, and so whether a change leaves
//! the user without a keyboard or mouse.
//!
//! Callers ask before they change anything and, when [`Lockout`] comes back, name the devices
//! and ask for confirmation. Two questions are covered:
//!
//! - [`after_rules`]: a rule set (what applying, reordering or deleting rules, or a changed
//!   `ImplicitPolicyTarget`, would leave) evaluated against the connected devices, the way the
//!   daemon evaluates a device that appears. The daemon does not re-evaluate devices that are
//!   already connected when rules change, so this is what happens at the next re-plug, KVM switch,
//!   resume that re-enumerates the device, or boot ([`When::Reenumeration`]). The same goes for
//!   Locked, which affects devices as they appear, not those connected now. A device behind a
//!   hub, dock or dongle the rules do not allow is lost with it ([`fates`]): the kernel never
//!   enumerates what is behind a hub that is not authorized. A root hub is not such a hub
//!   ([`is_root_hub`]): the daemon keeps the controllers that are there when it starts as they
//!   are (`PresentControllerPolicy`, `keep` by default) instead of asking the rules.
//! - [`after_blocking`]: devices authorized as blocked right now ([`When::Now`]), together with
//!   everything behind them: blocking a hub, dock or dongle takes down the devices whose
//!   `parent-hash` chain leads to it.
//!
//! # What counts as input
//!
//! A device with an interface of class `03` (HID), [`is_input`]. Built-in keyboards and
//! touchpads (i8042, I2C) and Bluetooth input are not USB and never appear in `USBGuard`; the
//! caller counts them (from `/sys/class/input`) and passes the number as `other_inputs`.
//! A warning comes only when no other input device would remain.
//!
//! # Evaluating rules
//!
//! The first rule that applies decides, then the implicit target (the daemon's
//! `RuleSet::getFirstMatchingRule`); see [`matching`] for the attribute and set-operator
//! semantics. A device id is compared as text, as the daemon does: a rule whose id has an
//! upper-case digit (`allow id 046D:C31C`) fits no device ([`id_fits_no_device`]), since a
//! device's id is in lower case. That rule is taken whatever its target: the daemon does not pass over a `match`
//! or `device` rule to the next one. It cannot apply such a target
//! (`DeviceManagerBase::sysfsApplyTarget` throws "Unknown rule target"), and a device whose
//! insertion fails is rejected (`DeviceManagerBase::processDeviceInsertion`). So a `match` or
//! `device` rule that applies counts as [`Fate::Lost`]: with
//! `match id 046d:*` before `allow id 046d:c31c`, that keyboard is lost.
//! A condition in `if` that cannot be known offline (everything but `true` and `false`) makes
//! the rule "maybe": a device that such a rule may decide ends as [`Fate::Unsure`] when the
//! outcomes differ. The guard is conservative: a device is only counted as remaining when it is
//! certain to be allowed, so a lock-out that depends on a condition is reported as
//! [`Certainty::Possible`].

mod matching;
#[cfg(test)]
mod tests;

use crate::daemon::{Device, DeviceHandle, DeviceTarget};
use crate::devices::Kind;
use crate::rule::{InterfaceType, Rule, Target};

pub use matching::{Subject, Verdict, applies, id_fits_no_device};

/// What rules do with a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Every outcome is allow.
    Stays,
    /// Every outcome leaves the device not authorized: block, reject, or a `match` or `device`
    /// rule, which the daemon cannot apply and rejects the device over.
    Lost,
    /// A condition that cannot be evaluated offline decides between allow and not authorized.
    Unsure,
}

/// How sure a [`Lockout`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Certainty {
    /// No input device is left, whatever the unknown conditions say.
    Certain,
    /// No input device is certain to be left, but a condition might allow one.
    Possible,
}

/// When the devices stop working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Right away: the devices are connected now.
    Now,
    /// When they are next enumerated: re-plugs, KVM switches, devices that re-enumerate after
    /// suspend, and boot. The devices connected now keep working.
    Reenumeration,
}

/// An input device that would stop working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtRisk {
    pub device: DeviceHandle,
    /// [`Fate::Lost`] or [`Fate::Unsure`].
    pub fate: Fate,
}

/// A change that would leave no input device. The devices that would stop working are in
/// [`Self::devices`], in the order they were given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lockout {
    pub certainty: Certainty,
    pub when: When,
    pub devices: Vec<AtRisk>,
}

/// Whether a device is an input device: any of its interfaces has class `03` (HID: keyboards,
/// mice, boot keyboard `03:01:01`, boot mouse `03:01:02`).
#[must_use]
pub fn is_input(device: &Device) -> bool {
    Subject::from_rule(&device.rule)
        .interfaces()
        .iter()
        .any(|i| {
            matches!(
                i,
                InterfaceType::Class(3)
                    | InterfaceType::Subclass(3, _)
                    | InterfaceType::Protocol(3, _, _)
            )
        })
}

/// What `rules` then `implicit` do with a device. The device's own state is not used: this is
/// the decision the daemon would take when the device appears.
#[must_use]
pub fn fate(device: &Device, rules: &[Rule], implicit: DeviceTarget) -> Fate {
    let subject = Subject::from_rule(&device.rule);
    let (mut allow, mut lost) = (false, false);
    let mut note = |target: Target| {
        if target == Target::Allow {
            allow = true;
        } else {
            lost = true;
        }
    };
    let mut decided = false;
    for rule in rules {
        match applies(rule, &subject) {
            Verdict::No => {}
            Verdict::Yes => {
                note(rule.target());
                decided = true;
                break;
            }
            Verdict::Maybe => note(rule.target()),
        }
    }
    if !decided {
        note(implicit.target());
    }
    match (allow, lost) {
        (true, false) => Fate::Stays,
        (false, _) => Fate::Lost,
        (true, true) => Fate::Unsure,
    }
}

/// A root hub: a hub whose parent is not a USB device. The daemon gives such a device the hash of
/// its controller's sysfs path as `parent-hash` (`DeviceBase.cpp`), so its parent hash is the hash of
/// no listed device (`hashes`, from [`hashes_of`]); a device rule without one counts too.
#[must_use]
pub fn is_root_hub(device: &Device, hashes: &[Vec<u8>]) -> bool {
    let subject = Subject::from_rule(&device.rule);
    if Kind::of_interfaces(subject.interfaces()) != [Kind::Hub] {
        return false;
    }
    let parent = subject.parent_hash();
    parent.is_empty() || !hashes.iter().any(|hash| hash == parent)
}

/// The hash of each device, in their order, for [`is_root_hub`].
#[must_use]
pub fn hashes_of(devices: &[Device]) -> Vec<Vec<u8>> {
    devices
        .iter()
        .map(|device| Subject::from_rule(&device.rule).hash().to_vec())
        .collect()
}

impl Fate {
    /// The worse of two: [`Self::Lost`], then [`Self::Unsure`], then [`Self::Stays`].
    const fn worse(self, other: Self) -> Self {
        match (self, other) {
            (Self::Lost, _) | (_, Self::Lost) => Self::Lost,
            (Self::Unsure, _) | (_, Self::Unsure) => Self::Unsure,
            (Self::Stays, Self::Stays) => Self::Stays,
        }
    }
}

/// What `rules` then `implicit` do with each of `devices`, in their order, counting what is in
/// the way: a device is reached only through the hubs its `parent-hash` chain leads to, so it
/// gets the worst [`fate`] of itself and of them. A hub the rules block makes everything behind
/// it [`Fate::Lost`], one that a condition decides makes it [`Fate::Unsure`] at best.
///
/// A parent that is not in `devices` (the controller a root hub hangs from) is ignored, and so
/// is a root hub ([`is_root_hub`]): the daemon keeps a controller that is there when it starts
/// as it is (`PresentControllerPolicy`, `keep` by default), so a root hub the rules do not
/// allow still works after a boot and takes nothing with it. Where
/// several devices have the parent's hash (the daemon's hash does not cover the port, so two
/// hubs of the same model can share it), the worst of them counts.
#[must_use]
pub fn fates(devices: &[Device], rules: &[Rule], implicit: DeviceTarget) -> Vec<Fate> {
    let subjects: Vec<Subject> = devices
        .iter()
        .map(|d| Subject::from_rule(&d.rule))
        .collect();
    let hashes = hashes_of(devices);
    let in_the_way: Vec<bool> = devices.iter().map(|d| !is_root_hub(d, &hashes)).collect();
    let mut fates: Vec<Fate> = devices.iter().map(|d| fate(d, rules, implicit)).collect();
    // A fate only gets worse, so this ends, whatever the chains look like.
    loop {
        let mut changed = false;
        for child in 0..devices.len() {
            let parent = subjects[child].parent_hash();
            if parent.is_empty() {
                continue;
            }
            let reached = (0..devices.len())
                .filter(|&p| in_the_way[p] && hashes[p] == parent)
                .fold(fates[child], |fate, p| fate.worse(fates[p]));
            if reached != fates[child] {
                fates[child] = reached;
                changed = true;
            }
        }
        if !changed {
            return fates;
        }
    }
}

/// The input devices that would stop working once `rules` and `implicit` are in force, if that
/// leaves no input device.
///
/// `devices` are the connected devices (`Daemon::list_devices` with a `match` query),
/// `rules` the whole rule set in evaluation order and `other_inputs` the number of input
/// devices that are not USB. Each device counts with what is in its way ([`fates`]). A device
/// that is blocked now and stays blocked does not stop working, so it is not listed; one that is
/// blocked now and would be allowed counts as remaining, since it works from the next
/// enumeration.
#[must_use]
pub fn after_rules(
    devices: &[Device],
    rules: &[Rule],
    implicit: DeviceTarget,
    other_inputs: usize,
) -> Option<Lockout> {
    let entries = devices
        .iter()
        .zip(fates(devices, rules, implicit))
        .filter(|(d, _)| is_input(d));
    decide(entries, other_inputs, When::Reenumeration)
}

/// The input devices that would stop working if `blocked` were blocked or rejected now, with
/// everything connected through them, if that leaves no input device.
///
/// A handle that is not in `devices` is ignored.
#[must_use]
pub fn after_blocking(
    devices: &[Device],
    blocked: &[DeviceHandle],
    other_inputs: usize,
) -> Option<Lockout> {
    let subjects: Vec<Subject> = devices
        .iter()
        .map(|d| Subject::from_rule(&d.rule))
        .collect();
    let mut down: Vec<bool> = devices
        .iter()
        .map(|d| blocked.contains(&d.handle))
        .collect();
    loop {
        let before = down.iter().filter(|d| **d).count();
        for child in 0..devices.len() {
            let parent = subjects[child].parent_hash();
            if !down[child]
                && !parent.is_empty()
                && (0..devices.len()).any(|p| down[p] && subjects[p].hash() == parent)
            {
                down[child] = true;
            }
        }
        if down.iter().filter(|d| **d).count() == before {
            break;
        }
    }
    let entries = devices
        .iter()
        .enumerate()
        .filter(|(_, d)| is_input(d))
        .map(|(at, d)| {
            let stays = !down[at] && d.target == DeviceTarget::Allow;
            (d, if stays { Fate::Stays } else { Fate::Lost })
        });
    decide(entries, other_inputs, When::Now)
}

fn decide<'a>(
    entries: impl Iterator<Item = (&'a Device, Fate)>,
    other_inputs: usize,
    when: When,
) -> Option<Lockout> {
    let (mut sure, mut maybe, mut devices) = (other_inputs, other_inputs, Vec::new());
    for (device, fate) in entries {
        match fate {
            Fate::Stays => {
                sure += 1;
                maybe += 1;
            }
            Fate::Unsure => maybe += 1,
            Fate::Lost => {}
        }
        if fate != Fate::Stays && device.target == DeviceTarget::Allow {
            devices.push(AtRisk {
                device: device.handle,
                fate,
            });
        }
    }
    (sure == 0 && !devices.is_empty()).then_some(Lockout {
        certainty: if maybe == 0 {
            Certainty::Certain
        } else {
            Certainty::Possible
        },
        when,
        devices,
    })
}
