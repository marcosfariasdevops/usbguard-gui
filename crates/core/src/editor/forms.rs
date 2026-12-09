//! What the editor of a preset offers at each moment, decided here so that every frontend only shows it: the text
//! typed against the text saved ([`TextEditor`]), what a rule's row offers ([`RuleOffer`]) and Add rule's form
//! ([`AddForm`]). Each goes by what the session says the preset allows now ([`Allowed`]).

use super::{Action, EditError, TextProblem, rule_problem, text_problem};
use crate::rule::Target;
use crate::text::Message;
use crate::text::pages::{self, presets::Fixed};

/// What the preset allows of its editor now, as the session says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    /// A rule can be added, changed, moved or deleted and the text saved: no edit is under way.
    pub edit: bool,
    /// Apply can be asked for from the editor.
    pub apply: bool,
    /// It is the active preset and the live rules moved away from it.
    pub modified: bool,
}

/// The editor of a preset's whole text: the text as the preset held it when it was loaded or saved last, and what
/// is typed over it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextEditor {
    original: String,
    typed: String,
}

/// What the editor of a preset's text offers now ([`TextEditor::state`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate answer the page shows on its own"
)]
pub struct TextState {
    /// What is typed differs from the text saved: closing the editor asks first.
    pub changed: bool,
    /// Why what is typed cannot be saved, and where; `None` when it can.
    pub problem: Option<TextProblem>,
    /// Save can be used: something was typed, it can be saved, and the preset can be edited now.
    pub save: bool,
    /// Discard can be used: something was typed.
    pub discard: bool,
    /// Apply can be used: nothing typed waits, and the session lets the preset be applied.
    pub apply: bool,
    /// The note that the active preset was modified shows: over nothing typed.
    pub modified_notice: bool,
}

impl TextState {
    /// The words of the problem, if there is one.
    #[must_use]
    pub fn problem_words(&self) -> Option<Message> {
        self.problem
            .as_ref()
            .and_then(|problem| Message::edit_error(&problem.error, true))
    }

    /// Where the problem is, line and column from 1; `None` when it has no place to go to.
    #[must_use]
    pub fn problem_at(&self) -> Option<(usize, usize)> {
        self.problem
            .as_ref()
            .filter(|problem| problem.line > 0)
            .map(|problem| (problem.line, problem.column))
    }
}

impl TextEditor {
    /// Takes the preset's text as it is stored now, in place of what was typed.
    pub fn load(&mut self, stored: &str) {
        stored.clone_into(&mut self.original);
        stored.clone_into(&mut self.typed);
    }

    /// What is typed now.
    pub fn set_typed(&mut self, typed: &str) {
        typed.clone_into(&mut self.typed);
    }

    #[must_use]
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The text as it was loaded or saved last: what a save expects to replace.
    #[must_use]
    pub fn original(&self) -> &str {
        &self.original
    }

    /// What the editor offers now, while the preset allows `allowed`.
    #[must_use]
    pub fn state(&self, allowed: Allowed) -> TextState {
        let changed = self.typed != self.original;
        let problem = text_problem(&self.typed);
        TextState {
            changed,
            save: changed && problem.is_none() && allowed.edit,
            problem,
            discard: changed,
            apply: !changed && allowed.apply,
            modified_notice: allowed.modified && !changed,
        }
    }

    /// An edit of the preset ended with `action`, `done` when it went through, and the preset's text is `stored`
    /// now. Once the editor's own save went through it loads the text again, in the form the preset keeps, and
    /// answers true: the page shows [`TextEditor::typed`] again.
    pub fn edited(&mut self, action: Action, done: bool, stored: &str) -> bool {
        let reload = done && action == Action::Text;
        if reload {
            self.load(stored);
        }
        reload
    }
}

/// The targets Change to offers: the ones a rule of a preset may decide by.
const CHANGE_TO: [(Target, Fixed); 3] = [
    (Target::Allow, Fixed::Allow),
    (Target::Block, Fixed::Block),
    (Target::Reject, Fixed::Reject),
];

/// Whether Change to offers `target`: `match` and `device` are targets of the rule language too, and decide nothing.
#[must_use]
pub fn changes_to(target: Target) -> bool {
    CHANGE_TO.iter().any(|(offered, _)| *offered == target)
}

/// A target Change to offers, with its words and whether the rule has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetChoice {
    pub target: Target,
    pub words: Message,
    pub chosen: bool,
}

/// What the row of a rule in a preset's editor offers now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleOffer {
    /// Enabled, Change to and Delete take a click: the preset can be edited now.
    pub edit: bool,
    /// Move up takes a click: the rule is not the first.
    pub move_up: bool,
    /// Move down takes a click: the rule is not the last.
    pub move_down: bool,
    /// What Change to offers, in order.
    pub targets: Vec<TargetChoice>,
}

impl RuleOffer {
    /// The offer of the rule at `at` among `rules`, which decides by `target`, while the preset allows `allowed`.
    #[must_use]
    pub fn of(at: usize, rules: usize, target: Option<Target>, allowed: Allowed) -> Self {
        Self {
            edit: allowed.edit,
            move_up: allowed.edit && at > 0,
            move_down: allowed.edit && at + 1 < rules,
            targets: CHANGE_TO
                .iter()
                .map(|(offered, fixed)| TargetChoice {
                    target: *offered,
                    words: Message::Fixed(pages::Fixed::Presets(*fixed)),
                    chosen: target == Some(*offered),
                })
                .collect(),
        }
    }
}

/// Add rule's form: the rule Allow always writes for a connected device, or one typed. A frontend keeps it as the
/// user fills it in and shows what [`AddForm::state`] says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddForm {
    /// The connected devices can be read, so a rule can be made from one.
    connected: bool,
    /// How many connected devices the form lists.
    devices: usize,
    /// A rule is typed, else made from a device.
    pub typed: bool,
    /// The device chosen, by its place in the list.
    pub device: Option<usize>,
    /// The rule typed.
    pub rule: String,
}

/// What Add rule's form offers now ([`AddForm::state`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a separate answer the form shows on its own"
)]
pub struct AddState {
    /// From a device can be chosen: the connected devices can be read.
    pub from_device: bool,
    /// The list of devices and Only this port take input: From a device is chosen.
    pub device_fields: bool,
    /// The rule's field takes input: a rule is typed.
    pub rule_field: bool,
    /// Why the rule typed cannot be added; `None` while nothing is typed and for a rule that can.
    pub problem: Option<Message>,
    /// Add can be used.
    pub add: bool,
}

/// What Add sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddChoice {
    /// The rule typed.
    Typed(String),
    /// The rule for the device at this place in the list.
    Device(usize),
}

impl AddForm {
    /// The form as it opens with `devices` connected devices listed, `connected` when they can be read: From a
    /// device with the first one chosen when there is one, else typed.
    #[must_use]
    pub fn new(connected: bool, devices: usize) -> Self {
        let from_device = connected && devices > 0;
        Self {
            connected,
            devices,
            typed: !from_device,
            device: from_device.then_some(0),
            rule: String::new(),
        }
    }

    /// What the form offers now, while the preset allows `allowed`.
    #[must_use]
    pub fn state(&self, allowed: Allowed) -> AddState {
        let problem: Option<EditError> = self.typed.then(|| rule_problem(&self.rule)).flatten();
        let ready = if self.typed {
            problem.is_none()
        } else {
            self.connected && self.device.is_some_and(|at| at < self.devices)
        };
        AddState {
            from_device: self.connected,
            device_fields: !self.typed,
            rule_field: self.typed,
            // an empty field is not yet wrong
            problem: problem
                .filter(|_| !self.rule.is_empty())
                .and_then(|error| Message::edit_error(&error, false)),
            add: ready && allowed.edit,
        }
    }

    /// What Add sends now; `None` while the form cannot be added.
    #[must_use]
    pub fn choice(&self) -> Option<AddChoice> {
        if !self
            .state(Allowed {
                edit: true,
                ..Allowed::default()
            })
            .add
        {
            return None;
        }
        Some(if self.typed {
            AddChoice::Typed(self.rule.clone())
        } else {
            AddChoice::Device(self.device?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDIT: Allowed = Allowed {
        edit: true,
        apply: true,
        modified: true,
    };

    #[test]
    fn the_text_offers_save_and_discard_once_typed_and_apply_only_over_nothing_typed() {
        let mut editor = TextEditor::default();
        editor.load("allow id 1234:5678\n");
        let loaded = editor.state(EDIT);
        assert!(!loaded.changed && !loaded.save && !loaded.discard);
        assert!(loaded.apply && loaded.modified_notice);

        editor.set_typed("allow id 1234:5678\nblock id 3333:4444\n");
        let typed = editor.state(EDIT);
        assert!(typed.changed && typed.save && typed.discard);
        assert!(!typed.apply, "save or discard first");
        assert!(!typed.modified_notice, "not over what is typed");
        assert_eq!(editor.original(), "allow id 1234:5678\n");

        // the session says whether the preset can be edited and applied now
        let busy = editor.state(Allowed::default());
        assert!(busy.changed && !busy.save && busy.discard);
    }

    #[test]
    fn text_that_is_not_rules_cannot_be_saved_and_says_where() {
        let mut editor = TextEditor::default();
        editor.load("");
        editor.set_typed("allow id 1234:5678\nno rule\n");
        let state = editor.state(EDIT);
        assert!(state.changed && !state.save);
        assert_eq!(state.problem_at(), Some((2, 1)));
        assert_eq!(state.problem_words(), Some(Message::TextInvalidRule));
        editor.set_typed("allow id 1234:5678\0");
        let state = editor.state(EDIT);
        assert_eq!(state.problem_at(), None, "a NUL has no line to go to");
        assert_eq!(state.problem_words(), Some(Message::TextNul));
    }

    #[test]
    fn only_its_own_save_that_went_through_loads_the_text_again() {
        let mut editor = TextEditor::default();
        editor.load("allow id 1234:5678\n");
        editor.set_typed("allow  id 1234:5678\n");
        assert!(!editor.edited(Action::Text, false, "allow id 1234:5678\n"));
        assert!(!editor.edited(Action::Add, true, "stored\n"));
        assert_eq!(
            editor.typed(),
            "allow  id 1234:5678\n",
            "what is typed stays"
        );
        assert!(editor.edited(Action::Text, true, "allow id 1234:5678\n"));
        assert_eq!(editor.typed(), "allow id 1234:5678\n");
        assert!(!editor.state(EDIT).changed);
    }

    #[test]
    fn a_rule_moves_only_where_there_is_room_and_offers_the_targets_that_decide() {
        let first = RuleOffer::of(0, 3, Some(Target::Block), EDIT);
        assert!(first.edit && !first.move_up && first.move_down);
        let last = RuleOffer::of(2, 3, None, EDIT);
        assert!(last.move_up && !last.move_down);
        let only = RuleOffer::of(0, 1, None, EDIT);
        assert!(!only.move_up && !only.move_down);
        let busy = RuleOffer::of(1, 3, None, Allowed::default());
        assert!(!busy.edit && !busy.move_up && !busy.move_down);

        let targets: Vec<(Target, bool)> = first
            .targets
            .iter()
            .map(|choice| (choice.target, choice.chosen))
            .collect();
        assert_eq!(
            targets,
            [
                (Target::Allow, false),
                (Target::Block, true),
                (Target::Reject, false)
            ]
        );
        assert_eq!(
            first.targets[0].words,
            Message::Fixed(pages::Fixed::Presets(Fixed::Allow))
        );
        assert!(changes_to(Target::Reject));
        assert!(!changes_to(Target::Match) && !changes_to(Target::Device));
    }

    #[test]
    fn add_opens_on_a_connected_device_else_on_a_typed_rule() {
        let form = AddForm::new(true, 2);
        assert!(!form.typed);
        assert_eq!(form.device, Some(0));
        let state = form.state(EDIT);
        assert!(state.from_device && state.device_fields && !state.rule_field && state.add);
        assert_eq!(form.choice(), Some(AddChoice::Device(0)));

        for form in [AddForm::new(true, 0), AddForm::new(false, 2)] {
            assert!(form.typed, "{form:?}");
            assert!(!form.state(EDIT).add, "nothing typed yet");
        }
        assert!(!AddForm::new(false, 2).state(EDIT).from_device);
        assert!(
            !AddForm::new(true, 2).state(Allowed::default()).add,
            "not while the preset cannot be edited"
        );
    }

    #[test]
    fn a_typed_rule_says_why_it_cannot_be_added_once_something_is_typed() {
        let mut form = AddForm::new(true, 1);
        form.typed = true;
        let empty = form.state(EDIT);
        assert!(empty.rule_field && !empty.device_fields && !empty.add);
        assert_eq!(empty.problem, None, "an empty field is not yet wrong");
        form.rule = "allow nothing".into();
        let wrong = form.state(EDIT);
        assert!(!wrong.add);
        assert_eq!(wrong.problem, Some(Message::RuleInvalid));
        assert_eq!(form.choice(), None);
        form.rule = "block id 1234:5678".into();
        let good = form.state(EDIT);
        assert!(good.add && good.problem.is_none());
        assert_eq!(
            form.choice(),
            Some(AddChoice::Typed("block id 1234:5678".into()))
        );
    }
}
