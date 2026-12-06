//! The rule editor (#24): a preset's rules as an ordered list that the user adds to, retargets,
//! reorders and deletes from, one rule at a time; and the whole preset as rule text (#25), its
//! comments included, edited at once.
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
//! [`crate::rule::SET_MAX_RULES`]). It is then saved with [`Presets::set_document`], so the rules are
//! stored in canonical form.
//!
//! # Disabled rules
//!
//! A rule can be disabled ([`Edit::SetEnabled`]): it stays in the preset, in its place, and is
//! not applied. The list shows enabled and disabled rules, and `at` counts both. A disabled rule is left out
//! of everything that decides what the policy is: the lock-out guard, the apply plan and the
//! active preset's Modified comparison all read [`Document::rules`]. Disabling or enabling a rule is
//! guarded like any edit, since it can leave no keyboard working.
//!
//! # Rule text
//!
//! [`Edit::Text`] replaces the whole preset with text the user wrote ([`parse_text`]): it must be
//! within the shared cap, hold no NUL, and every line must be a rule, a comment or blank. A comment that is exactly `# off: ` and a rule is a
//! disabled rule, as the view shows it; `  # off: ` or `#off: ` is an ordinary comment. The first
//! line that is not is refused with the parser's line, column and token ([`EditError::Invalid`]).
//! Its `expected` is the preset's text as the view showed it. Rules are kept as the parser reads
//! them, so a clause the list does not describe (a condition, a label, a hash) survives an edit
//! in either view, and comments and blank lines stay where they were written.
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
use crate::presets::{self, ImportError, Presets, check_rule_count, check_text, parse_strict};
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
    /// Disables a rule (kept in the preset, not applied) or enables it again.
    SetEnabled {
        at: usize,
        enabled: bool,
    },
    /// Swaps a rule with the one before it.
    MoveUp {
        at: usize,
    },
    /// Swaps a rule with the one after it.
    MoveDown {
        at: usize,
    },
    /// Replaces the whole preset with this text, read by [`parse_text`].
    Text(Document),
}

/// What an edit of a preset's rules is, as its answer names it and the title of its lock-out
/// question goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A rule added: a typed one, or the one for a connected device.
    Add,
    Target,
    Enabled,
    Delete,
    MoveUp,
    MoveDown,
    /// The preset's whole text.
    Text,
    /// A port's rule template ([`crate::ports::templates`]).
    PortTemplate,
}

impl Edit {
    /// What the edit is.
    #[must_use]
    pub const fn action(&self) -> Action {
        match self {
            Self::Add(_) => Action::Add,
            Self::SetTarget { .. } => Action::Target,
            Self::Delete { .. } => Action::Delete,
            Self::SetEnabled { .. } => Action::Enabled,
            Self::MoveUp { .. } => Action::MoveUp,
            Self::MoveDown { .. } => Action::MoveDown,
            Self::Text(_) => Action::Text,
        }
    }

    /// The rule the edit is about, if it names one.
    const fn at(&self) -> Option<usize> {
        match self {
            Self::Add(_) | Self::Text(_) => None,
            Self::SetTarget { at, .. }
            | Self::Delete { at }
            | Self::SetEnabled { at, .. }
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
    /// The rule at `at` as the list showed it (canonical form); for [`Edit::Text`] the preset's
    /// whole text as the view showed it; ignored for [`Edit::Add`].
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
        let mut devices =
            crate::daemon::readable(daemon.list_devices(&Rule::new(Target::Match)).await?)?;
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
    /// The typed text is not a rule; for [`Edit::Text`], the first line that is not one.
    Invalid(ParseError),
    /// The text holds a NUL character, so it is not rule text.
    Nul,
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
    /// A stable name for the logs, which the KDE frontend's keys for its QML agree with: no UI
    /// text. A frontend decides by the session's `Problem`, not by this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Changed => "changed",
            Self::AtEdge => "atEdge",
            Self::Empty => "empty",
            Self::NotOneRule => "notOneRule",
            Self::Invalid(_) => "invalidRule",
            Self::Nul => "nul",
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
            presets::Error::NotFound | presets::Error::Name(_) | presets::Error::Unparsed(_) => {
                Self::NotFound
            }
        }
    }
}

/// The places of the rule lines in `document`, in order, the disabled ones too.
fn rule_lines(document: &Document) -> Vec<usize> {
    document
        .lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| matches!(line, Line::Rule(_) | Line::Disabled(_)).then_some(at))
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

/// Reads the whole text of a preset written by the user: within the shared cap, no NUL, and every
/// line a rule, a comment or blank. Rules may decide nothing (`match`), as in a rule file.
///
/// # Errors
/// [`EditError::TooLarge`], [`EditError::Nul`], [`EditError::Invalid`] for the first line that is
/// not a rule (its line, column and token), [`EditError::TooManyRules`].
pub fn parse_text(text: &str) -> Result<Document, EditError> {
    check_text(text).map_err(|e| from_import(&e))?;
    parse_strict(text).map_err(|e| from_import(&e))
}

/// What is wrong with the text of a whole preset, and where, as the Edit as Text page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextProblem {
    pub error: EditError,
    /// 1-based; 0 unless the error is [`EditError::Invalid`], the first line that is not a rule.
    pub line: usize,
    /// 1-based, in characters; 0 as `line`.
    pub column: usize,
}

/// Checks the text of a whole preset without saving it: `None` when [`parse_text`] reads it.
#[must_use]
pub fn text_problem(text: &str) -> Option<TextProblem> {
    let error = parse_text(text).err()?;
    let (line, column) = match &error {
        EditError::Invalid(at) => (at.line, at.column),
        _ => (0, 0),
    };
    Some(TextProblem {
        error,
        line,
        column,
    })
}

/// What is wrong with a rule typed by the user, `None` when [`parse_one`] reads it.
#[must_use]
pub fn rule_problem(text: &str) -> Option<EditError> {
    parse_one(text).err()
}

/// A list a frontend sends as one text: the items between commas, trimmed, none empty.
#[must_use]
pub fn split_list(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Edit {
    /// Gives the rule at `at` the target a keyword names (`allow`, `block`, `reject`, `match`, ...);
    /// a word that names none gives `match`, which the editor then refuses as deciding nothing.
    #[must_use]
    pub fn target_by_keyword(at: usize, keyword: &str) -> Self {
        Self::SetTarget {
            at,
            target: Target::from_keyword(keyword).unwrap_or(Target::Match),
        }
    }

    /// Moves the rule at `at` up or down one place.
    #[must_use]
    pub const fn moved(at: usize, up: bool) -> Self {
        if up {
            Self::MoveUp { at }
        } else {
            Self::MoveDown { at }
        }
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

/// The preset's rules, enabled and disabled, as rows of the list, in plain terms as the rules page shows
/// them, each with whether it is disabled; a row's `id` is its place, from 0.
#[must_use]
pub fn rows(document: &Document, ids: &UsbIds) -> Vec<(Row, bool)> {
    document
        .entries()
        .zip(0..)
        .map(|((rule, disabled), at)| {
            let row = Row::new(
                &RuleLine {
                    id: RuleId(at),
                    text: rule.to_string(),
                    rule: Ok(rule.clone()),
                },
                ids,
            );
            (row, disabled)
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
                Line::Rule(rule) | Line::Disabled(rule) if rule.to_string() == expected => {}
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
            if let Line::Rule(rule) | Line::Disabled(rule) = &mut out.lines[place] {
                rule.set_target(*target);
            }
        }
        (Edit::SetEnabled { enabled, .. }, Some((_, place))) => {
            if let Line::Rule(rule) | Line::Disabled(rule) = &out.lines[place] {
                let rule = rule.clone();
                out.lines[place] = if *enabled {
                    Line::Rule(rule)
                } else {
                    Line::Disabled(rule)
                };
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
        (Edit::Text(text), _) => {
            if document.to_string() != expected {
                return Err(EditError::Changed);
            }
            out = text.clone();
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

fn from_import(error: &ImportError) -> EditError {
    match error {
        ImportError::Invalid(error) => EditError::Invalid(error.clone()),
        ImportError::Nul => EditError::Nul,
        other => cap(other),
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
    presets.set_document(&request.preset, after)?;
    Ok(())
}
