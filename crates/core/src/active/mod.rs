//! The active preset (#23): the preset the live policy was last moved to, whether it still equals
//! it, and moving the live policy to a preset.
//!
//! # Equals
//!
//! The live policy equals a preset when the preset's rules, in order, are the rules `listRules`
//! gives, each compared as the daemon keeps it ([`Rule::key`]): the order a rule's attributes
//! are written in does not count, since the daemon lists them in its own. Comments, a rule's
//! trailing one included, and blank lines in the preset do not count either. The order of the
//! rules and of the values in an attribute does. A preset with a line the parser does not
//! understand cannot be applied, and so never equals the live policy.
//!
//! # The active preset
//!
//! The Helper keeps it (ADR 0025) and the frontend hands what `ReadState` says to
//! [`Tracker::set_active`]; without the Helper, or with one that lacks the method, there is none, and
//! with it go Modified, Save into preset, Re-apply and the rule Allow always adds to it. The Helper
//! makes a preset active when an apply of it succeeds ([`Tracker::applied`] takes that in at once),
//! and on `SetActivePreset` when an apply left unfinished is settled by finishing it
//! ([`Tracker::settled`]; the preset it was for is noted in the user's state file as
//! `applying-preset` until then) or when the user saves the live policy as a new preset that equals
//! it ([`Tracker::adopt`]): those two say which preset to name. It clears the key when that preset
//! is deleted; a preset that cannot be read shows as not active, and the key is left alone.
//!
//! The daemon says nothing when its rules change, so the app lists them on start, on window focus
//! and every few minutes while connected (the connection loop's `Command::Refresh`), and hands each
//! listing to [`Tracker::listed`]. Listing never writes and never prompts. When the listing no
//! longer equals the active preset, [`Status::Modified`]: the user can save the live policy into the
//! preset or apply the preset again.
//!
//! Allow always adds its rule to the active preset too, but only while the preset is not modified:
//! [`Tracker::allow_always_started`] notes whether it equals the live policy then, and the first
//! listing after the request that is the preset plus that one allow rule (and minus the block rule
//! Allow always may have replaced) is written into it. Anything else is drift and stays drift.
//! Only that change is made in the preset: the allow rule's line is added where the live policy
//! has it (after the last rule when it came last) and the replaced rule's line is removed. Its
//! comments, its blank lines and the way its other rules are written stay as they are.
//!
//! # Applying
//!
//! [`review`] reads what applying would do: the [`Diff`] against the live rules (each rule added,
//! removed or moved; a removal can be a rule an administrator put in `rules.d`, since the daemon lists
//! the rules of every file there and does not say which file a rule is in), the password prompts it
//! costs and a lock-out. [`apply()`] goes through [`crate::apply`]: through the helper in one prompt
//! when it is installed, else one prompt per write. Both are refused while Paused is on: the
//! lock-out guard and what the rules decide are judged against the live `ImplicitPolicyTarget`,
//! which is allow while Paused. Locked does not stop them.

#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};

use crate::apply::{self, Helper, Resolution, Store, Via};
use crate::daemon::{Daemon, Device, DeviceTarget, Error, Parameter, ParameterName, RuleLine};
use crate::devices::{UsbIds, device_names, lockout_names};
use crate::first_run;
use crate::presets::{self, Preset, Presets};
use crate::rule::{BroadRule, Document, Line, Rule, Target, broad_rules};
use crate::store::{File, Problem, State};

/// How the live policy stands against the active preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// There is no active preset.
    None,
    /// The live rules are not known (not connected, or the listing failed).
    Unknown,
    /// The live policy equals the active preset.
    Active,
    /// It no longer does.
    Modified,
}

impl Status {
    /// The status [`Status::key`] names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        [Self::None, Self::Unknown, Self::Active, Self::Modified]
            .into_iter()
            .find(|status| status.key() == key)
    }

    /// A stable name for the QML: no UI text.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unknown => "unknown",
            Self::Active => "active",
            Self::Modified => "modified",
        }
    }
}

/// A live rule in canonical form, or as the daemon wrote it when the parser does not understand it.
fn canonical(line: &RuleLine) -> String {
    line.rule
        .as_ref()
        .map_or_else(|_| line.text.clone(), ToString::to_string)
}

/// What a live rule is compared by: its [`Rule::key`], or its text as the daemon wrote it when
/// the parser does not understand it.
fn key_of(line: &RuleLine) -> String {
    line.rule
        .as_ref()
        .map_or_else(|_| line.text.clone(), Rule::key)
}

fn keys<'a>(rules: impl IntoIterator<Item = &'a Rule>) -> Vec<String> {
    rules.into_iter().map(Rule::key).collect()
}

/// Whether the live policy equals `preset` (see the module documentation).
#[must_use]
pub fn equals(preset: &Preset, live: &[RuleLine]) -> bool {
    preset.unparsed_count() == 0
        && preset.rule_count() == live.len()
        && preset
            .rules()
            .zip(live)
            .all(|(rule, line)| line.rule.as_ref().is_ok_and(|l| l.same_as(rule)))
}

/// The rules of a preset that can be applied.
///
/// # Errors
/// [`Failure::Unparsed`] with the number of lines the parser does not understand.
pub fn applicable(preset: &Preset) -> Result<Vec<Rule>, Failure> {
    match preset.unparsed_count() {
        0 => Ok(preset.rules().cloned().collect()),
        n => Err(Failure::Unparsed(n)),
    }
}

/// What moving the live rules to a preset adds, removes and moves, each rule as the daemon lists
/// it ([`Rule::key`]): its attributes in the daemon's order, without its comment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// In the preset and not live, in the preset's order.
    pub added: Vec<String>,
    /// Live and not in the preset, in the live order. Rules from any file of `rules.d` are among them.
    pub removed: Vec<String>,
    /// In both, but in another place relative to the others, in the preset's order.
    pub moved: Vec<String>,
}

impl Diff {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.moved.is_empty()
    }
}

/// The [`Diff`] from `live` to `to`, both as what the rules are compared by ([`Rule::key`]), so a
/// rule written in another attribute order or with a comment is not a difference. The k-th copy
/// of a rule in one pairs with its k-th copy in the other; of the pairs, the longest run that
/// keeps its order stays, and the rest moved.
#[must_use]
pub fn diff(live: &[String], to: &[String]) -> Diff {
    let mut at: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (i, text) in live.iter().enumerate() {
        at.entry(text.as_str()).or_default().push_back(i);
    }
    let mut out = Diff::default();
    let mut pairs = Vec::new();
    let mut paired = vec![false; live.len()];
    for (j, text) in to.iter().enumerate() {
        match at.get_mut(text.as_str()).and_then(VecDeque::pop_front) {
            Some(i) => {
                paired[i] = true;
                pairs.push((j, i));
            }
            None => out.added.push(text.clone()),
        }
    }
    out.removed = live
        .iter()
        .zip(&paired)
        .filter(|(_, p)| !**p)
        .map(|(t, _)| t.clone())
        .collect();
    let order: Vec<usize> = pairs.iter().map(|p| p.1).collect();
    let kept = longest_increasing(&order);
    out.moved = pairs
        .iter()
        .enumerate()
        .filter(|(k, _)| !kept[*k])
        .map(|(_, (j, _))| to[*j].clone())
        .collect();
    out
}

/// Which items of `seq` make up one longest strictly increasing subsequence.
fn longest_increasing(seq: &[usize]) -> Vec<bool> {
    // tails[l]: the index in seq of the smallest last item of an increasing run of length l + 1
    let mut tails: Vec<usize> = Vec::new();
    let mut before = vec![None; seq.len()];
    for (k, &value) in seq.iter().enumerate() {
        let len = tails.partition_point(|&t| seq[t] < value);
        before[k] = len.checked_sub(1).map(|l| tails[l]);
        if len == tails.len() {
            tails.push(k);
        } else {
            tails[len] = k;
        }
    }
    let mut kept = vec![false; seq.len()];
    let mut at = tails.last().copied();
    while let Some(k) = at {
        kept[k] = true;
        at = before[k];
    }
    kept
}

/// The change Allow always made to the live policy, for the active preset to take.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Allowed {
    /// It replaced the first rule, a block or reject rule: that rule goes.
    removes_first: bool,
    /// The rule it added goes before the preset's rule at this place, counted after the removal;
    /// the number of rules means after the last one.
    at: usize,
    /// The allow rule it added, as the daemon lists it.
    rule: Rule,
}

/// The change that turns `preset` (its rules' keys) into `live`, when it is one Allow always
/// makes: one allow rule inserted, or the first rule (a block or reject rule) removed and an
/// allow rule appended.
fn allow_always_of(preset: &[String], live: &[RuleLine]) -> Option<Allowed> {
    let allow = |line: &RuleLine| {
        line.rule
            .as_ref()
            .ok()
            .filter(|r| r.target() == Target::Allow)
            .cloned()
    };
    let live_keys: Vec<String> = live.iter().map(key_of).collect();
    if live.len() == preset.len() + 1 {
        let at = live_keys
            .iter()
            .zip(preset)
            .take_while(|(l, p)| l == p)
            .count();
        let rule = allow(&live[at])?;
        return (live_keys[at + 1..] == preset[at..]).then_some(Allowed {
            removes_first: false,
            at,
            rule,
        });
    }
    if live.len() == preset.len() && !preset.is_empty() {
        let first_blocks = crate::rule::parse_rule(&preset[0])
            .is_ok_and(|r| matches!(r.target(), Target::Block | Target::Reject));
        let last = live.len() - 1;
        let rule = allow(&live[last])?;
        return (first_blocks && live_keys[..last] == preset[1..]).then_some(Allowed {
            removes_first: true,
            at: last,
            rule,
        });
    }
    None
}

impl Allowed {
    /// `document` with the change made and nothing else touched: comments, blank lines and the
    /// way every other rule is written stay. The new rule's line goes right before the rule it
    /// came before in the live policy, or right after the last rule (so before any comment that
    /// closes the file) when it came last.
    fn made_in(&self, document: &Document) -> Document {
        let mut out = document.clone();
        let places = |doc: &Document| -> Vec<usize> {
            (0..doc.lines.len())
                .filter(|&i| matches!(doc.lines[i], Line::Rule(_)))
                .collect()
        };
        if self.removes_first
            && let Some(&first) = places(&out).first()
        {
            out.lines.remove(first);
        }
        let rules = places(&out);
        let place = match (rules.get(self.at), rules.last()) {
            (Some(&before), _) => before,
            (None, Some(&last)) => last + 1,
            (None, None) => out.lines.len(),
        };
        if out.lines.is_empty() {
            out.final_newline = true;
        }
        out.lines.insert(place, Line::Rule(self.rule.clone()));
        out
    }
}

/// The copy of the preset `id` the live policy is compared with: the one applying writes, or the
/// draft of a preset never saved.
fn compared<'a>(presets: &'a Presets, id: &str) -> Option<&'a Preset> {
    presets.saved_copy(id).or_else(|| presets.get(id))
}

/// What [`Tracker::listed`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    /// The rule Allow always added was written into the active preset.
    Absorbed,
    /// It could not be written; the preset shows modified.
    NotAbsorbed(presets::Error),
}

/// An Allow always that may add its rule to the active preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Absorb {
    Off,
    /// The preset equalled the live policy when it started. `ended`: the request is over, and
    /// `listings` have come since.
    Armed {
        ended: bool,
        listings: u8,
    },
}

/// The active preset and the last listing of the live rules.
#[derive(Debug)]
pub struct Tracker {
    file: File<State>,
    /// The active preset's id as the Helper last said, or as an apply through it just made it.
    active: Option<String>,
    /// Whether the Helper keeps the active preset: it answered `ReadState`.
    helper: bool,
    live: Option<Vec<RuleLine>>,
    absorb: Absorb,
}

impl Tracker {
    /// `file` is the user's state file, for the notes of [`State`]; there is no active preset
    /// until [`Tracker::set_active`] says the Helper has one.
    #[must_use]
    pub const fn new(file: File<State>) -> Self {
        Self {
            file,
            active: None,
            helper: false,
            live: None,
            absorb: Absorb::Off,
        }
    }

    /// Takes in the active preset as the Helper's `ReadState` says; `helper`: there is a Helper
    /// that answers it. Without one there is no active preset.
    pub fn set_active(&mut self, id: Option<String>, helper: bool) {
        self.helper = helper;
        self.active = id.filter(|_| helper);
    }

    /// The id of the preset an unfinished apply was moving to, if one was left.
    #[must_use]
    pub fn applying_id(&self) -> Option<&str> {
        self.file.value().applying_preset.as_deref()
    }

    /// The active preset's id as the Helper says, if there is one, whether or not it can be read.
    #[must_use]
    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// The active preset's id, when it can be read from `presets`: one that cannot shows as not
    /// active.
    #[must_use]
    pub fn shown<'a>(&'a self, presets: &Presets) -> Option<&'a str> {
        self.active().filter(|id| compared(presets, id).is_some())
    }

    /// Why the state file is not used, if it is not.
    #[must_use]
    pub const fn problem(&self) -> Option<&Problem> {
        self.file.problem()
    }

    /// The live rules as last listed, if they are known.
    #[must_use]
    pub fn live(&self) -> Option<&[RuleLine]> {
        self.live.as_deref()
    }

    /// The live rules as the text of a rule file.
    #[must_use]
    pub fn live_text(&self) -> Option<String> {
        self.live.as_ref().map(|lines| {
            let mut text = String::new();
            for line in lines {
                text.push_str(&canonical(line));
                text.push('\n');
            }
            text
        })
    }

    /// How the live policy stands against the active preset: against the copy that applying it
    /// writes ([`Presets::saved_copy`]), so unsaved changes in a draft do not count (the list shows
    /// them as unsaved changes); a preset never saved (a draft, ADR 0020) is compared as it is.
    #[must_use]
    pub fn status(&self, presets: &Presets) -> Status {
        let Some(preset) = self.shown(presets).and_then(|id| compared(presets, id)) else {
            return Status::None;
        };
        match &self.live {
            None => Status::Unknown,
            Some(live) if equals(preset, live) => Status::Active,
            Some(_) => Status::Modified,
        }
    }

    /// The preset `old` was saved into the store as `new` (ADR 0020): one an unfinished apply was
    /// moving to and its "not reviewed" mark (#72) follow it.
    ///
    /// # Errors
    /// The state file's problem when the change cannot be written.
    pub fn moved(&mut self, old: &str, new: &str) -> Result<(), Problem> {
        if old == new {
            return Ok(());
        }
        self.file.update(|state| state.moved(old, new))
    }

    /// The diff from the live rules to `preset`, when they are known.
    #[must_use]
    pub fn diff(&self, preset: &Preset) -> Option<Diff> {
        let live: Vec<String> = self.live.as_ref()?.iter().map(key_of).collect();
        Some(diff(&live, &keys(preset.rules())))
    }

    /// Whether to offer saving the live policy as a preset: there is no active preset, the live
    /// rules are known, and no preset equals them.
    #[must_use]
    pub fn offers_save(&self, presets: &Presets) -> bool {
        self.shown(presets).is_none()
            && self
                .live
                .as_ref()
                .is_some_and(|live| !presets.presets().iter().any(|p| equals(p, live)))
    }

    /// The ids of the presets imported and not applied since (#72).
    #[must_use]
    pub fn unreviewed(&self) -> &[String] {
        &self.file.value().unreviewed_presets
    }

    /// Drops the "not reviewed" marks of presets that were deleted. A presets directory that
    /// cannot be listed, or saved presets not known yet, say nothing about them, so the marks stay.
    /// The active preset is the Helper's: it clears it when the preset is deleted.
    ///
    /// # Errors
    /// The state file's problem when the change cannot be written.
    pub fn check(&mut self, presets: &Presets) -> Result<(), Problem> {
        // an import or a delete marks or drops in another holder of the file
        self.file.refresh();
        if !presets.store_known() {
            return Ok(());
        }
        // a damaged file keeps its id and may be repaired, so its mark stays
        let gone = |id: &String| {
            presets.get(id).is_none() && !presets.damaged().iter().any(|d| d.id == *id)
        };
        if presets.problem().is_none() && self.unreviewed().iter().any(gone) {
            self.file
                .update(|state| state.unreviewed_presets.retain(|id| !gone(id)))?;
        }
        Ok(())
    }

    /// An apply of the preset `id` is about to start: it is noted, so a change left unfinished
    /// still knows which preset it was for after the app restarts.
    ///
    /// # Errors
    /// The state file's problem when the note cannot be written.
    pub fn applying(&mut self, id: &str) -> Result<(), Problem> {
        let id = id.to_owned();
        self.file.update(|state| state.applying_preset = Some(id))
    }

    /// An apply of the preset `id` ended. When it succeeded the Helper made it the active preset,
    /// and it is shown so until the Helper's state is read again. If it was left unfinished the
    /// note of [`Tracker::applying`] stays for [`Tracker::settled`]; otherwise it goes.
    ///
    /// # Errors
    /// The state file's problem when the change cannot be written.
    pub fn applied<T>(&mut self, id: &str, result: &Result<T, Failure>) -> Result<(), Problem> {
        let id = id.to_owned();
        match result {
            Ok(_) => {
                if self.helper {
                    self.active = Some(id.clone());
                }
                self.file.update(|state| {
                    state.drop_unreviewed(&id);
                    state.applying_preset = None;
                })
            }
            Err(failure) if failure.unfinished() => Ok(()),
            Err(_) => self.file.update(|state| state.applying_preset = None),
        }
    }

    /// An unfinished change was settled (`done`) the way `resolution` says. Finishing it makes the
    /// preset it was moving to active: its id comes back, for the frontend to name to the Helper
    /// (`SetActivePreset`), and it is shown so until the Helper's state is read again. Restoring the
    /// old rules keeps the active preset as it was.
    ///
    /// # Errors
    /// The state file's problem when the change cannot be written.
    pub fn settled(
        &mut self,
        resolution: Resolution,
        done: bool,
    ) -> Result<Option<String>, Problem> {
        if !done || self.file.value().applying_preset.is_none() {
            return Ok(None);
        }
        let mut finished = None;
        self.file.update(|state| {
            let target = state.applying_preset.take();
            if resolution == Resolution::FinishTarget
                && let Some(id) = target
            {
                state.drop_unreviewed(&id);
                finished = Some(id);
            }
        })?;
        Ok(self.name(finished))
    }

    /// Whether `id` equals the live policy, as a preset just made from it does: then it is the
    /// active preset, for the frontend to name to the Helper (`SetActivePreset`), and shown so until
    /// the Helper's state is read again. Without the Helper there is none.
    #[must_use]
    pub fn adopt(&mut self, presets: &Presets, id: &str) -> bool {
        let equal =
            matches!((compared(presets, id), &self.live), (Some(p), Some(live)) if equals(p, live));
        equal && self.name(Some(id.to_owned())).is_some()
    }

    /// An apply of the preset `id` found the live rules equal to it and wrote nothing, so the
    /// Helper was not asked and has not made it the active preset. Like [`Tracker::adopt`]: the id to
    /// name to the Helper (`SetActivePreset`), shown as active until its state is read again. Without
    /// the Helper there is none.
    #[must_use]
    pub fn applied_unchanged(&mut self, id: &str) -> Option<String> {
        self.name(Some(id.to_owned()))
    }

    /// `id` is to be the active preset; it is, as far as this run shows, with the Helper. The id to
    /// name to the Helper, if any.
    fn name(&mut self, id: Option<String>) -> Option<String> {
        let id = id.filter(|_| self.helper)?;
        self.active = Some(id.clone());
        Some(id)
    }

    /// Save into preset: the active preset's rules become the live ones.
    ///
    /// # Errors
    /// [`presets::Error::NotFound`] with no active preset or no listing; what writing fails with.
    pub fn save_into(&self, presets: &mut Presets) -> Result<(), presets::Error> {
        let (Some(id), Some(text)) = (self.shown(presets), self.live_text()) else {
            return Err(presets::Error::NotFound);
        };
        presets.set_rules(id, &text)
    }

    /// An Allow always was asked for: its rule goes into the active preset if that equals the live
    /// policy now.
    pub fn allow_always_started(&mut self, presets: &Presets) {
        self.absorb = if self.status(presets) == Status::Active {
            Absorb::Armed {
                ended: false,
                listings: 0,
            }
        } else {
            Absorb::Off
        };
    }

    /// The Allow always ended; `changed`: it may have written to the policy.
    pub fn allow_always_ended(&mut self, changed: bool) {
        self.absorb = match self.absorb {
            Absorb::Armed { .. } if changed => Absorb::Armed {
                ended: true,
                listings: 0,
            },
            _ => Absorb::Off,
        };
    }

    /// A listing of the live rules, or `None` when they are not known now (not connected, the
    /// listing failed). Writes the rule an Allow always added into the active preset, as the module
    /// documentation says; never writes to the daemon.
    pub fn listed(&mut self, live: Option<Vec<RuleLine>>, presets: &mut Presets) -> Heard {
        self.live = live;
        let Absorb::Armed {
            ended: true,
            listings,
        } = self.absorb
        else {
            return Heard::Nothing;
        };
        let (Some(id), Some(live)) = (self.active().map(str::to_owned), self.live.as_ref()) else {
            self.absorb = Absorb::Off;
            return Heard::Nothing;
        };
        let Some(preset) = compared(presets, &id).cloned() else {
            self.absorb = Absorb::Off;
            return Heard::Nothing;
        };
        if equals(&preset, live) {
            // a listing made before the rule was written may still come; after two, give up
            self.absorb = if listings >= 1 {
                Absorb::Off
            } else {
                Absorb::Armed {
                    ended: true,
                    listings: listings + 1,
                }
            };
            return Heard::Nothing;
        }
        self.absorb = Absorb::Off;
        if preset.unparsed_count() > 0 {
            return Heard::Nothing;
        }
        let Some(allowed) = allow_always_of(&keys(preset.rules()), live) else {
            return Heard::Nothing;
        };
        // with a store the rule goes into the draft, which Save then takes in (ADR 0020); its place
        // was found in the saved copy, so only a draft with the same rules takes it (ADR 0022)
        let base = match presets.get(&id) {
            Some(draft) if presets.unsaved(&id) => {
                if keys(draft.rules()) != keys(preset.rules()) {
                    return Heard::Nothing;
                }
                draft.document()
            }
            _ => preset.document(),
        };
        let document = allowed.made_in(base);
        match presets.set_document(&id, document) {
            Ok(()) => Heard::Absorbed,
            Err(error) => Heard::NotAbsorbed(error),
        }
    }
}

/// Why a preset was not applied, or not entirely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No preset has this id.
    NotFound,
    /// The preset has this many lines the parser does not understand. Nothing was written.
    Unparsed(usize),
    /// Paused is on: end it first. Nothing was written.
    Paused,
    /// The change itself failed, as the first-run policy's does.
    Change(first_run::Failure),
}

impl Failure {
    /// A stable name for the logs, which the KDE frontend's keys for its QML agree with: no UI
    /// text. A frontend decides by the session's `Problem`, not by this.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Unparsed(_) => "unparsed",
            Self::Paused => "paused",
            Self::Change(failure) => failure.key(),
        }
    }

    /// The system's own words, for the failures that have any.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::Unparsed(n) => n.to_string(),
            Self::Change(failure) => failure.detail(),
            _ => String::new(),
        }
    }

    /// The system's own text, English, for the log: never shown (see [`Failure::detail`]).
    #[must_use]
    pub fn raw(&self) -> String {
        match self {
            Self::Change(failure) => failure.raw(),
            _ => String::new(),
        }
    }

    /// Some writes went through and the journal is kept: the interrupted-change page settles it.
    #[must_use]
    pub const fn unfinished(&self) -> bool {
        matches!(self, Self::Change(failure) if failure.unfinished())
    }

    /// The rule the daemon refused to take, in canonical form, for `rejected` (its reason is
    /// [`Failure::detail`]); else empty.
    #[must_use]
    pub fn rejected_rule(&self) -> String {
        match self {
            Self::Change(failure) => failure.rejected_rule().to_owned(),
            _ => String::new(),
        }
    }

    /// The input devices that would stop working, for a lock-out.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Change(first_run::Failure::Lockout(names)) => names.clone(),
            _ => Vec::new(),
        }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Change(error.into())
    }
}

/// Refuses while Paused is on.
async fn not_paused<D: Daemon>(daemon: &D) -> Result<(), Failure> {
    match daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    {
        Parameter::ImplicitPolicyTarget(DeviceTarget::Allow) => Err(Failure::Paused),
        Parameter::ImplicitPolicyTarget(_) => Ok(()),
        Parameter::InsertedDevicePolicy(_) => Err(Error::Incompatible(
            "ImplicitPolicyTarget came back as another parameter".to_owned(),
        )
        .into()),
    }
}

async fn devices_of<D: Daemon>(daemon: &D) -> Result<Vec<Device>, Failure> {
    Ok(crate::daemon::readable(
        daemon.list_devices(&Rule::new(Target::Match)).await?,
    )?)
}

const fn options(other_inputs: usize, allow_lockout: bool, helper: bool) -> apply::Options {
    apply::Options {
        other_inputs,
        allow_lockout,
        through_helper: helper,
    }
}

/// What applying a preset would do, from reads only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub diff: Diff,
    /// The password prompts it costs: one with the helper, else one per write; 0 when the live
    /// policy already is the preset and every device follows it.
    pub prompts: usize,
    /// The input devices that would stop working, when that leaves none: applying then needs the
    /// user's confirmation.
    pub lockout: Option<Vec<String>>,
    /// The devices the change leaves as they are, by reason.
    pub held_back: HeldBack,
    /// Every broad rule of the preset ([`broad_rules`]), in its order, to be shown apart in the
    /// review; `live` marks those the live policy has already. The apply is the review that
    /// clears "not reviewed", so it lists them all, not only what changes.
    pub broad: Vec<BroadRule>,
}

/// The names of the devices [`apply::Plan::undetermined`] lists, by [`apply::Why`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldBack {
    /// The rules allow them, but not the hub they are plugged into: they stay blocked.
    pub hub: Vec<String>,
    /// A condition the app cannot evaluate decides them.
    pub condition: Vec<String>,
    /// The first rule that applies is a `match` or `device` rule, which the daemon cannot apply.
    pub unapplicable: Vec<String>,
}

impl HeldBack {
    fn of(devices: &[crate::daemon::Device], held: &[apply::Held]) -> Self {
        let mut out = Self::default();
        for one in held {
            let list = match one.why {
                apply::Why::BehindBlockedHub => &mut out.hub,
                apply::Why::Condition => &mut out.condition,
                apply::Why::Unapplicable => &mut out.unapplicable,
            };
            list.extend(device_names(devices, &[one.device]));
        }
        out
    }
}

/// The dry run of [`apply()`]; `helper`: the helper is installed.
///
/// # Errors
/// [`Failure::Unparsed`], [`Failure::Paused`]; what the reads fail with.
pub async fn review<D: Daemon>(
    daemon: &D,
    preset: &Preset,
    other_inputs: usize,
    helper: bool,
) -> Result<Review, Failure> {
    let target = applicable(preset)?;
    not_paused(daemon).await?;
    let live = daemon.list_rules(None).await?;
    let live = keys(live.iter().map(|r| &r.rule));
    let devices = devices_of(daemon).await?;
    let plan = apply::plan(daemon, &target, options(other_inputs, false, helper)).await?;
    let diff = diff(&live, &keys(&target));
    let broad = broad_rules(&target)
        .into_iter()
        .map(|b| BroadRule {
            live: !diff.added.contains(&b.rule),
            ..b
        })
        .collect();
    Ok(Review {
        diff,
        broad,
        prompts: plan.prompts(),
        lockout: plan
            .lockout_to_confirm()
            .map(|lockout| lockout_names(&devices, lockout)),
        held_back: HeldBack::of(&devices, &plan.undetermined),
    })
}

/// Moves the live policy to `preset` with [`crate::apply`]: through the `helper` in one prompt
/// (`via` a saved preset, whose name the prompt shows, or rules that are not one), or without it
/// one prompt per write; `confirmed`: the user saw the lock-out. The
/// caller then hands the result to [`Tracker::applied`].
///
/// # Errors
/// [`Failure::Unparsed`] and [`Failure::Paused`] before anything is read or written;
/// [`Failure::Change`], whose [`Failure::unfinished`] says whether a journal is left to settle.
pub async fn apply<D: Daemon, H: Helper>(
    daemon: &D,
    store: &Store,
    other_inputs: usize,
    (helper, via): (Option<&H>, Via<'_>),
    preset: &Preset,
    confirmed: bool,
) -> Result<apply::Outcome, Failure> {
    let target = applicable(preset)?;
    not_paused(daemon).await?;
    let devices = devices_of(daemon).await?;
    let options = options(other_inputs, confirmed, helper.is_some());
    match helper {
        Some(helper) => apply::apply_via(daemon, helper, store, via, &target, options).await,
        None => apply::apply(daemon, store, &target, options).await,
    }
    .map_err(|e| {
        Failure::Change(first_run::Failure::from_apply(
            e,
            &devices,
            &UsbIds::default(),
        ))
    })
}

impl Presets {
    /// What Save would change in the saved preset `id` (ADR 0020): its draft's enabled rules
    /// against the saved copy's, as the apply review compares the live rules with a preset; for a
    /// preset never saved every rule is added. `None` when it has no draft.
    #[must_use]
    pub fn save_diff(&self, id: &str) -> Option<Diff> {
        let draft = self.get(id).filter(|_| self.unsaved(id))?;
        let before = self
            .saved_copy(id)
            .map_or_else(Vec::new, |saved| keys(saved.rules()));
        Some(diff(&before, &keys(draft.rules())))
    }
}
