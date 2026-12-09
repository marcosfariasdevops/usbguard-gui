//! The rule editor: a rule added, changed, enabled, moved and deleted, the whole text edited, and
//! what it says when an edit cannot be made.

use std::sync::Arc;

use usbguard_gui_core::editor::{Action, Edit, TextEditor};
use usbguard_gui_core::rule::{Target, parse_rule};
use usbguard_gui_core::text::{Message, RowText, RulePage, Tone, pages};
use usbguard_gui_session::fake::FakeStore;
use usbguard_gui_session::{
    Answer, Asking, EditChange, EditRequest, Event, PresetAction, PresetRules, PresetsEvent,
    Problem,
};

use crate::common::{Frontend, Home, bus};
use crate::questions::{asked, reply};

const KEYBOARD: &str = "allow id 046d:c31c";
const STICK: &str = "allow id 0781:5567";

fn said(message: &Message) -> String {
    usbguard_gui_core::text::Text::english().show(message).text
}

/// The editor's view of the preset `id`.
struct Editor {
    app: Frontend,
    id: String,
}

impl Editor {
    /// A preset of `rules`, made through the session.
    fn start(home: &Home, rules: &str, other_inputs: usize) -> Self {
        let bus = bus(false, &[KEYBOARD]);
        bus.bus().other_inputs = other_inputs;
        let mut app = Frontend::start(home, &bus, Arc::new(FakeStore::default()));
        app.ui
            .session()
            .create_preset("Desk".to_owned(), rules.to_owned());
        let (id, answer) = app.done(PresetAction::Create);
        assert!(answer.is_done(), "{answer:?}");
        Self { app, id }
    }

    /// The rules of the preset as the last event showed them, each with whether it is disabled.
    fn rules(&self) -> PresetRules {
        self.app
            .latest_library()
            .rules(&self.id)
            .expect("the preset is listed")
    }

    /// The preset's whole text, as the last event showed it.
    fn text(&self) -> String {
        self.app.latest_library().text_of(&self.id)
    }

    fn texts(&self) -> Vec<String> {
        self.rules()
            .rows
            .iter()
            .map(|(row, _)| row.raw.clone())
            .collect()
    }

    /// Sends an edit; `from` is the rule it is made from, which the edit names as the list showed it, and whose
    /// label names the rule in a question. Returns its tag.
    fn send(&mut self, change: EditChange, from: Option<usize>) -> u64 {
        // an edit of one rule names it as the list showed it, one of the whole text names that
        let (expected, label) = match (&change, from) {
            (EditChange::Text(_), _) => (self.text(), String::new()),
            (_, Some(at)) => self
                .rules()
                .rows
                .get(at)
                .map_or_else(Default::default, |(row, _)| {
                    (row.raw.clone(), row.label().to_owned())
                }),
            (_, None) => (String::new(), String::new()),
        };
        let request = EditRequest::new(self.id.clone(), change, expected, label);
        let tag = request.tag;
        self.app.ui.mark();
        self.app.ui.session().edit_preset(request);
        tag
    }

    /// The end of the edit `tag`.
    fn ended(&mut self, tag: u64) -> Edited {
        self.app.until("the edit's end", |event| match event {
            Event::Presets(PresetsEvent::Edited {
                tag: done,
                answer,
                position,
                ..
            }) if *done == tag => Some(Edited {
                answer: answer.clone(),
                position: *position,
            }),
            _ => None,
        })
    }

    /// Makes an edit; `from` is the rule it is made from.
    fn edit(&mut self, change: EditChange, from: Option<usize>) -> Edited {
        let tag = self.send(change, from);
        self.ended(tag)
    }

    fn ok(&mut self, change: EditChange, from: Option<usize>) -> Edited {
        let edited = self.edit(change, from);
        assert!(edited.answer.is_done(), "{:?}", edited.answer);
        edited
    }
}

struct Edited {
    answer: Answer,
    position: Option<usize>,
}

#[test]
fn a_rule_is_added_changed_enabled_moved_and_deleted() {
    let home = Home::new();
    let mut editor = Editor::start(&home, &format!("{KEYBOARD}\n{STICK}\n"), 1);
    assert_eq!(editor.texts(), [KEYBOARD, STICK]);
    // what a row of the list says is core's, from the row the session sends: what the rule does, and its facts
    let (row, disabled) = editor.rules().rows[0].clone();
    assert_eq!(
        said(&Message::preset_rule_decision(&row)),
        "Allow any device of this model"
    );
    assert_eq!(Message::preset_rule_details(&row, disabled), None);
    assert_eq!(
        Message::preset_rule_details(&row, true).as_ref().map(said),
        Some("Disabled, not applied".to_owned())
    );
    // what a row offers is the session's: the first rule does not move up, the last does not move down, and Change
    // to offers the targets a rule decides by, the rule's own chosen
    let rules = editor.rules();
    let (first, last) = (rules.offer(0), rules.offer(1));
    assert!(first.edit && !first.move_up && first.move_down);
    assert!(last.move_up && !last.move_down);
    let chosen: Vec<Target> = first
        .targets
        .iter()
        .filter(|choice| choice.chosen)
        .map(|choice| choice.target)
        .collect();
    assert_eq!(chosen, [Target::Allow]);

    // add: after the last rule, which is where it is shown
    let edited = editor.ok(EditChange::Add("block id 1234:5678".to_owned()), None);
    assert_eq!(edited.position, Some(2));
    assert_eq!(editor.texts(), [KEYBOARD, STICK, "block id 1234:5678"]);

    // change: the target of the second rule
    let edited = editor.ok(
        EditChange::Rule(Edit::SetTarget {
            at: 1,
            target: Target::Reject,
        }),
        Some(1),
    );
    assert_eq!(edited.position, Some(1));
    assert_eq!(editor.rules().rows[1].0.target, Some(Target::Reject));

    // disable and enable again
    editor.ok(
        EditChange::Rule(Edit::SetEnabled {
            at: 2,
            enabled: false,
        }),
        Some(2),
    );
    assert!(editor.rules().rows[2].1, "the third rule is disabled");
    editor.ok(
        EditChange::Rule(Edit::SetEnabled {
            at: 2,
            enabled: true,
        }),
        Some(2),
    );
    assert!(!editor.rules().rows[2].1);

    // move: the rule is where the edit says it is
    let moved = editor.texts()[2].clone();
    let edited = editor.ok(EditChange::Rule(Edit::MoveUp { at: 2 }), Some(2));
    assert_eq!(edited.position, Some(1));
    assert_eq!(editor.texts()[1], moved);
    let edited = editor.ok(EditChange::Rule(Edit::MoveDown { at: 1 }), Some(1));
    assert_eq!(edited.position, Some(2));
    assert_eq!(editor.texts()[2], moved);
    // the first rule cannot go up
    let edited = editor.edit(EditChange::Rule(Edit::MoveUp { at: 0 }), Some(0));
    assert_eq!(edited.answer.problem, Some(Problem::AtEdge));
    assert_eq!(edited.answer.tone, Tone::Information, "nothing failed");
    assert!(edited.answer.message.is_some());

    // delete
    editor.ok(EditChange::Rule(Edit::Delete { at: 2 }), Some(2));
    assert_eq!(editor.texts().len(), 2);
    assert!(!editor.texts().contains(&moved));
}

#[test]
fn an_edit_that_cannot_be_made_says_why_and_changes_nothing() {
    let home = Home::new();
    let mut editor = Editor::start(&home, &format!("{KEYBOARD}\n{STICK}\n"), 1);
    let before = editor.texts();

    for (text, problem) in [
        ("", Problem::Empty),
        ("not a rule", Problem::InvalidRule),
        (
            "allow id 1111:2222\nallow id 3333:4444",
            Problem::NotOneRule,
        ),
    ] {
        let edited = editor.edit(EditChange::Add(text.to_owned()), None);
        assert_eq!(edited.answer.problem, Some(problem), "{text:?}");
        assert!(edited.answer.message.is_some(), "{text:?}");
    }
    // a rule that decides nothing
    let edited = editor.edit(
        EditChange::Rule(Edit::SetTarget {
            at: 1,
            target: Target::Match,
        }),
        Some(1),
    );
    assert_eq!(edited.answer.problem, Some(Problem::NotDeciding));
    // a list that is out of date
    let edited = editor.edit(EditChange::Rule(Edit::Delete { at: 1 }), None);
    assert_eq!(edited.answer.problem, Some(Problem::Changed));
    let edited = editor.edit(EditChange::Rule(Edit::Delete { at: 9 }), Some(1));
    assert_eq!(edited.answer.problem, Some(Problem::Changed));
    assert_eq!(editor.texts(), before, "nothing was changed");
}

#[test]
fn blocking_the_only_keyboard_waits_for_the_confirmation() {
    let home = Home::new();
    let mut editor = Editor::start(&home, &format!("{KEYBOARD}\n"), 0);
    let block = EditChange::Rule(Edit::SetTarget {
        at: 0,
        target: Target::Block,
    });

    // the edit waits for the answer to its own question, which the session asks finished and names the rule in
    let label = editor.rules().rows[0].0.label().to_owned();
    let tag = editor.send(block.clone(), Some(0));
    let (serial, question) = asked(&mut editor.app, Asking::Edit);
    assert_eq!(
        question.title,
        Message::lockout_change_title(Action::Target, false)
    );
    let Message::LockoutChange { device, names } = &question.text else {
        panic!("{question:?}");
    };
    assert_eq!(
        **device,
        RowText::rule_in_sentence(&label, RulePage::Preset)
    );
    assert_eq!(names.len(), 1, "{names:?}");
    assert_eq!(
        question.confirm,
        Message::Fixed(pages::Fixed::Presets(pages::presets::Fixed::ChangeAnyway))
    );
    assert!(question.risky);
    assert_eq!(editor.texts(), [KEYBOARD], "nothing was written");

    // cancelled, the edit ends with nothing to tell and nothing written
    reply(&mut editor.app, Asking::Edit, serial, false);
    let edited = editor.ended(tag);
    assert_eq!(edited.answer.problem, Some(Problem::Lockout));
    assert_eq!(edited.answer.message, None);
    assert_eq!(editor.texts(), [KEYBOARD], "nothing was written");

    // confirmed, the session makes the edit it held
    let tag = editor.send(block, Some(0));
    let (serial, _) = asked(&mut editor.app, Asking::Edit);
    reply(&mut editor.app, Asking::Edit, serial, true);
    let edited = editor.ended(tag);
    assert!(edited.answer.is_done(), "{:?}", edited.answer);
    assert_eq!(editor.rules().rows[0].0.target, Some(Target::Block));
}

#[test]
fn edit_as_text_replaces_the_rules_or_points_at_the_line_that_is_wrong() {
    let home = Home::new();
    let mut editor = Editor::start(&home, &format!("{KEYBOARD}\n{STICK}\n"), 1);
    let before = editor.texts();

    let edited = editor.edit(
        EditChange::Text(format!("{KEYBOARD}\nthis is no rule\n")),
        None,
    );
    assert_eq!(edited.answer.problem, Some(Problem::InvalidRule));
    assert!(edited.answer.message.is_some());
    assert!(
        edited.answer.tone.stays(),
        "a failure stays until dismissed"
    );
    let edited = editor.edit(EditChange::Text("allow id 1:2\0\n".to_owned()), None);
    assert_eq!(edited.answer.problem, Some(Problem::Nul));
    assert_eq!(editor.texts(), before, "nothing was changed");

    // the page keeps what is typed against the text as stored, and offers Save once it differs and can be saved
    let mut page = TextEditor::default();
    page.load(&editor.text());
    page.set_typed(&format!(
        "{KEYBOARD}\n# kept as written\nblock   id 1234:5678\n"
    ));
    let state = page.state(editor.rules().allowed());
    assert!(state.save && !state.apply, "{state:?}");
    let edited = editor.ok(EditChange::Text(page.typed().to_owned()), None);
    let saved = edited.answer.is_done();
    // what the page says of a saved text comes with the answer: the preset is not the active one
    assert_eq!(
        (edited.answer.message, edited.answer.tone),
        (Some(Message::text_saved(false)), Tone::Positive)
    );
    assert_eq!(editor.texts(), [KEYBOARD, "block id 1234:5678"]);
    // the save went through: the page loads the text again, in the form the preset keeps
    assert!(page.edited(Action::Text, saved, &editor.text()));
    assert_eq!(page.typed(), editor.text());
    assert!(!page.state(editor.rules().allowed()).changed);
    assert!(
        editor.text().contains("# kept as written"),
        "{}",
        editor.text()
    );
    assert_eq!(
        parse_rule(&editor.texts()[1]).unwrap().target(),
        Target::Block
    );
}

#[test]
fn the_text_page_checks_as_the_session_will_save() {
    let home = Home::new();
    let mut editor = Editor::start(&home, &format!("{KEYBOARD}\n"), 1);
    let bad = format!("{KEYBOARD}\nnot a rule\n");
    // what the page says while the user types is what saving then answers
    let problem =
        usbguard_gui_core::editor::text_problem(&bad).expect("the second line is no rule");
    assert_eq!(problem.line, 2);
    let edited = editor.edit(EditChange::Text(bad), None);
    assert_eq!(edited.answer.problem, Some(Problem::from(&problem.error)));
    assert_eq!(editor.texts(), [KEYBOARD], "nothing was changed");
    // and a text the check accepts is saved
    let good = format!("{KEYBOARD}\nblock id 1234:5678\n");
    assert_eq!(usbguard_gui_core::editor::text_problem(&good), None);
    editor.ok(EditChange::Text(good), None);
    assert_eq!(editor.texts().len(), 2);
}
