//! The rule editor (#24): a preset's rules as an ordered list that the user adds to, retargets,
//! reorders and deletes from, one rule at a time. Raw text for the whole preset is #25.
//!
//! # Order
//!
//! The rules are listed in the order `USBGuard` decides in: the first rule that matches a device
//! decides it, then the default for unknown devices. Applying a preset (#23) writes its rules in
//! this order, so moving a rule here moves it in the live policy at the next apply.
//!
//! # An edit
//!
//! An [`Edit`] names a rule by its place among the preset's rules (comments, blank lines and lines
//! the parser does not understand are not counted; they stay where they are) and carries the rule
//! the list showed there, so an edit made on a stale list (an Allow always wrote into the preset
//! meanwhile) is refused with [`EditError::Changed`]. Every edit is checked before anything is
//! written: a typed rule must be one rule that parses and decides (allow, block or reject), and the
//! preset must stay within the cap presets, raw text and import share ([`crate::rule::SET_MAX_BYTES`],
//! [`crate::rule::SET_MAX_RULES`]). It is then saved with [`Presets::set_rules`], so the rules are
//! stored in canonical form.
//!
//! Saving never writes to `USBGuard`. When the edited preset is the active one it no longer equals
//! the live policy, so it shows modified ([`crate::active::Tracker::status`]) until it is applied.
//!
//! # The lock-out guard
//!
//! Before saving, [`crate::guard::after_rules`] evaluates the connected devices against the
//! preset's rules before and after the edit, as applying the preset would ([`crate::apply`]). When
//! the edit leaves no keyboard or mouse that keeps working and that was not already so, the edit is
//! refused with [`EditError::Lockout`] until the user confirms it. A preset is only a file, so this
//! is a warning ahead of time: applying it runs the guard again against the devices then.

#[cfg(test)]
mod tests;

use crate::daemon::{
    Daemon, Device, DeviceHandle, DeviceTarget, Error as DaemonError, Parameter, ParameterName,
    Result as DaemonResult, RuleId, RuleLine,
};
use crate::devices::{UsbIds, lockout_names};
use crate::guard::{self, Lockout};
use crate::policy::{Options, ViaPort, rule_for};
use crate::presets::{self, ImportError, Presets, check_rule_count, check_text};
use crate::rule::{Document, Line, ParseError, Rule, Target, parse_rule};
use crate::rules_view::Row;

/// One change to a preset's rules. `at` counts the preset's rules from 0, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Adds a rule after the last one.
    Add(Rule),
    /// Gives a rule another target; what it matches stays.
    SetTarget {
        at: usize,
        target: Target,
    },
    Delete {
        at: usize,
    },
    /// Swaps a rule with the one before it.
    MoveUp {
        at: usize,
    },
    /// Swaps a rule with the one after it.
    MoveDown {
        at: usize,
    },
}

impl Edit {
    /// The rule the edit is about, if it names one.
    const fn at(&self) -> Option<usize> {
        match self {
            Self::Add(_) => None,
            Self::SetTarget { at, .. }
            | Self::Delete { at }
            | Self::MoveUp { at }
            | Self::MoveDown { at } => Some(*at),
        }
    }
}

/// An edit of one preset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub preset: String,
    pub edit: Edit,
    /// The rule at `at` as the list showed it (canonical form); ignored for [`Edit::Add`].
    pub expected: String,
    /// The user has seen the lock-out warning and wants the edit anyway.
    pub confirmed: bool,
}

/// What the guard needs to know about the computer. The default knows no device, so it guards
/// nothing: for when `USBGuard` cannot be reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surroundings {
    /// The connected devices; none when `USBGuard` cannot be reached, and then nothing is guarded.
    pub devices: Vec<Device>,
    /// The default for unknown devices the preset will be applied under.
    pub implicit: DeviceTarget,
    /// Input devices that are not USB (see [`crate::inputs`]).
    pub other_inputs: usize,
}

impl Default for Surroundings {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            implicit: DeviceTarget::Block,
            other_inputs: 0,
        }
    }
}

impl Surroundings {
    /// Reads the connected devices and the default for unknown devices. While Paused that default
    /// is allow, which a preset is never applied under (applying is refused then), so it is taken as
    /// block: the guard warns rather than misses.
    ///
    /// # Errors
    /// What the reads fail with.
    pub async fn read<D: Daemon>(daemon: &D, other_inputs: usize) -> DaemonResult<Self> {
        let mut devices = daemon.list_devices(&Rule::new(Target::Match)).await?;
        devices.sort_by_key(|d| d.handle);
        let implicit = match daemon
            .get_parameter(ParameterName::ImplicitPolicyTarget)
            .await?
        {
            Parameter::ImplicitPolicyTarget(DeviceTarget::Allow) => DeviceTarget::Block,
            Parameter::ImplicitPolicyTarget(target) => target,
            Parameter::InsertedDevicePolicy(_) => {
                return Err(DaemonError::Incompatible(
                    "ImplicitPolicyTarget came back as another parameter".to_owned(),
                ));
            }
        };
        Ok(Self {
            devices,
            implicit,
            other_inputs,
        })
    }
}

/// Why an edit was not saved. Nothing was written in any case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// No preset has this id.
    NotFound,
    /// The preset has no rule at this place, or it is not the rule the list showed: the list is old.
    Changed,
    /// The first rule cannot move up, nor the last one down.
    AtEdge,
    /// The typed text is empty.
    Empty,
    /// The typed text is more than one line.
    NotOneRule,
    /// The typed text is not a rule.
    Invalid(ParseError),
    /// The rule decides nothing: its target is not allow, block or reject.
    NotDeciding,
    /// The device is no longer connected.
    Gone,
    /// The preset would be over [`crate::rule::SET_MAX_BYTES`].
    TooLarge,
    /// The preset would have more than [`crate::rule::SET_MAX_RULES`] rules.
    TooManyRules,
    /// No keyboard or mouse would keep working; `names` are the input devices that would stop.
    Lockout {
        lockout: Lockout,
        names: Vec<String>,
    },
    /// The preset could not be written; the text says why.
    Unwritable(String),
}

impl EditError {
    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Changed => "changed",
            Self::AtEdge => "atEdge",
            Self::Empty => "empty",
            Self::NotOneRule => "notOneRule",
            Self::Invalid(_) => "invalidRule",
            Self::NotDeciding => "notDeciding",
            Self::Gone => "gone",
            Self::TooLarge => "tooLarge",
            Self::TooManyRules => "tooManyRules",
            Self::Lockout { .. } => "lockout",
            Self::Unwritable(_) => "unwritable",
        }
    }

    /// The parser's or the system's own words, for the errors that have any.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Invalid(error) => error.to_string(),
            Self::Unwritable(why) => why.clone(),
            _ => String::new(),
        }
    }
}

impl From<presets::Error> for EditError {
    fn from(error: presets::Error) -> Self {
        match error {
            presets::Error::Unwritable(why) => Self::Unwritable(why),
            presets::Error::NotFound | presets::Error::Name(_) => Self::NotFound,
        }
    }
}

/// The places of the rule lines in `document`, in order.
fn rule_lines(document: &Document) -> Vec<usize> {
    document
        .lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| matches!(line, Line::Rule(_)).then_some(at))
        .collect()
}

const fn decides(target: Target) -> bool {
    matches!(target, Target::Allow | Target::Block | Target::Reject)
}

/// Reads a rule typed by the user: one line that parses to a rule that decides.
///
/// # Errors
/// [`EditError::Empty`], [`EditError::NotOneRule`], [`EditError::Invalid`],
/// [`EditError::NotDeciding`].
pub fn parse_one(text: &str) -> Result<Rule, EditError> {
    let text = text.trim_matches([' ', '\t', '\n', '\r']);
    if text.is_empty() {
        return Err(EditError::Empty);
    }
    if text.contains(['\n', '\r']) {
        return Err(EditError::NotOneRule);
    }
    let rule = parse_rule(text).map_err(EditError::Invalid)?;
    if decides(rule.target()) {
        Ok(rule)
    } else {
        Err(EditError::NotDeciding)
    }
}

/// The rule Allow always writes for a connected device (`crate::devices::actions`): it allows the
/// device by its ID, name, serial and interfaces, in any port unless `only_port`.
///
/// # Errors
/// [`EditError::Gone`] when no connected device has this handle.
pub fn rule_for_device(
    devices: &[Device],
    handle: DeviceHandle,
    only_port: bool,
) -> Result<Rule, EditError> {
    let device = devices
        .iter()
        .find(|d| d.handle == handle)
        .ok_or(EditError::Gone)?;
    let via_port = if only_port {
        ViaPort::Always
    } else {
        ViaPort::Never
    };
    Ok(rule_for(device, Options { via_port }).0)
}

/// The preset's rules as rows of the list, in plain terms as the rules page shows them; a row's
/// `id` is its place, from 0.
#[must_use]
pub fn rows(document: &Document, ids: &UsbIds) -> Vec<Row> {
    document
        .rules()
        .zip(0..)
        .map(|(rule, at)| {
            Row::new(
                &RuleLine {
                    id: RuleId(at),
                    text: rule.to_string(),
                    rule: Ok(rule.clone()),
                },
                ids,
            )
        })
        .collect()
}

/// `document` with `edit` made.
fn edited(document: &Document, edit: &Edit, expected: &str) -> Result<Document, EditError> {
    let places = rule_lines(document);
    let mut out = document.clone();
    let place = match edit.at() {
        Some(at) => {
            let place = *places.get(at).ok_or(EditError::Changed)?;
            match &document.lines[place] {
                Line::Rule(rule) if rule.to_string() == expected => {}
                _ => return Err(EditError::Changed),
            }
            Some((at, place))
        }
        None => None,
    };
    match (edit, place) {
        (Edit::Add(rule), _) => {
            if !decides(rule.target()) {
                return Err(EditError::NotDeciding);
            }
            if out.lines.is_empty() {
                out.final_newline = true;
            }
            out.lines.push(Line::Rule(rule.clone()));
        }
        (Edit::SetTarget { target, .. }, Some((_, place))) => {
            if !decides(*target) {
                return Err(EditError::NotDeciding);
            }
            if let Line::Rule(rule) = &mut out.lines[place] {
                rule.set_target(*target);
            }
        }
        (Edit::Delete { .. }, Some((_, place))) => {
            out.lines.remove(place);
            if out.lines.is_empty() {
                out.final_newline = false;
            }
        }
        (Edit::MoveUp { .. }, Some((at, place))) => {
            let other = at.checked_sub(1).ok_or(EditError::AtEdge)?;
            out.lines.swap(place, places[other]);
        }
        (Edit::MoveDown { .. }, Some((at, place))) => {
            let other = places.get(at + 1).ok_or(EditError::AtEdge)?;
            out.lines.swap(place, *other);
        }
        (_, None) => return Err(EditError::Changed),
    }
    Ok(out)
}

fn cap(error: &ImportError) -> EditError {
    match error {
        ImportError::TooManyRules => EditError::TooManyRules,
        _ => EditError::TooLarge,
    }
}

/// The lock-out the edit causes, if any: `after` leaves no input device and `before` did not, or
/// not with the same devices.
fn lockout(before: &Document, after: &Document, around: &Surroundings) -> Option<Lockout> {
    let judge = |document: &Document| {
        let rules: Vec<Rule> = document.rules().cloned().collect();
        guard::after_rules(
            &around.devices,
            &rules,
            around.implicit,
            around.other_inputs,
        )
    };
    let after = judge(after)?;
    (judge(before).as_ref() != Some(&after)).then_some(after)
}

/// Makes `request` in `presets` and saves the preset, after the checks of the module
/// documentation.
///
/// # Errors
/// An [`EditError`]; nothing is written then.
pub fn apply_edit(
    presets: &mut Presets,
    request: &Request,
    around: &Surroundings,
) -> Result<(), EditError> {
    let preset = presets.get(&request.preset).ok_or(EditError::NotFound)?;
    let before = preset.document();
    let after = edited(before, &request.edit, &request.expected)?;
    let text = after.to_string();
    check_text(&text).map_err(|e| cap(&e))?;
    check_rule_count(&after).map_err(|e| cap(&e))?;
    if !request.confirmed
        && let Some(lockout) = lockout(before, &after, around)
    {
        let names = lockout_names(&around.devices, &lockout);
        return Err(EditError::Lockout { lockout, names });
    }
    presets.set_rules(&request.preset, &text)?;
    Ok(())
}
