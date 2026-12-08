//! The questions the services thread asks and holds (#365): a way out of an interrupted change and an edit or a port
//! template that would leave no keyboard or mouse, and Apply's review. Each is asked finished; the change waits here
//! until the frontend answers, and is withdrawn when its page, its preset or the daemon is gone.

use usbguard_gui_core::text::{Message, Question};

use super::editor::Waiting;
use super::{Answer, PresetsEvent, Problem, Services};
use crate::question::{Asking, Serials};
use crate::{Event, Guide};

/// The changes that wait for the answer to their question.
#[derive(Default)]
pub struct Held {
    /// The way out of the interrupted change: `true` restores the old rules.
    settle: Option<bool>,
    /// The preset to apply, and whether its review found a lock-out, so the apply is confirmed.
    apply: Option<(String, bool)>,
    /// The edit of a preset's rules.
    edit: Option<Waiting>,
    /// The port's rule template.
    template: Option<Waiting>,
    serials: Serials,
}

impl Services {
    fn ask_question(&mut self, asking: Asking, question: Question) {
        let serial = self.held.serials.ask(asking);
        self.emit(Event::Asked {
            asking,
            serial,
            question,
        });
    }

    fn withdraw_question(&mut self, asking: Asking) {
        self.held.serials.close(asking);
        self.emit(Event::Withdrawn(asking));
    }

    /// Settling the interrupted change the way `restore` says would leave `names` without a keyboard or mouse.
    pub(super) fn ask_settle(&mut self, restore: bool, names: &[String]) {
        self.held.settle = Some(restore);
        self.ask_question(Asking::Settle, Message::settle_lockout(restore, names));
    }

    /// The review of applying the preset `id` ended: Apply's question, which says Apply anyway after a lock-out.
    pub(super) fn ask_apply(&mut self, id: String, prompts: usize, locked_out: bool) {
        let question = Message::apply_question(self.name_of(&id), prompts, locked_out);
        self.held.apply = Some((id, locked_out));
        self.ask_question(Asking::Apply, question);
    }

    /// The edit `waiting` would leave `names` without a keyboard or mouse; it waits, unanswered, until the user
    /// answers. An edit of the same kind that waited before is dropped.
    pub(super) fn ask_edit(&mut self, waiting: Waiting, names: &[String]) {
        let asking = waiting.asking();
        let question = waiting.lockout_question(names);
        let slot = if asking == Asking::Template {
            &mut self.held.template
        } else {
            &mut self.held.edit
        };
        if let Some(before) = slot.replace(waiting) {
            self.edit_dropped(&before);
        }
        self.ask_question(asking, question);
    }

    /// An edit that waited for an answer is dropped: its request ends, telling nothing, and the presets can be
    /// edited again.
    fn edit_dropped(&mut self, waiting: &Waiting) {
        self.editing.retain(|(tag, _)| *tag != waiting.tag);
        self.emit(Event::Presets(PresetsEvent::Edited {
            tag: waiting.tag,
            action: waiting.action(),
            answer: Answer::failed(Problem::Lockout, None),
            position: None,
        }));
        self.refresh_library();
    }

    /// Drops the edit and the port template that wait for an answer, withdrawing their questions: the page that
    /// asked them has left (the window shows another section), or the services thread recovers from a panic.
    pub(super) fn drop_held_edits(&mut self) {
        for asking in [Asking::Edit, Asking::Template] {
            let held = if asking == Asking::Template {
                self.held.template.take()
            } else {
                self.held.edit.take()
            };
            if let Some(waiting) = held {
                self.withdraw_question(asking);
                self.edit_dropped(&waiting);
            }
        }
    }

    /// The user answered the question of `asking` asked with `serial`: `confirm` makes the change it held,
    /// confirmed. An answer to a question that is no longer open does nothing.
    pub(crate) fn answer(&mut self, asking: Asking, serial: u64, confirm: bool) {
        if !self.held.serials.answers(asking, serial) {
            return;
        }
        match asking {
            Asking::Settle => {
                if let Some(restore) = self.held.settle.take()
                    && confirm
                {
                    self.settle(restore, true);
                }
            }
            Asking::Apply => {
                if let Some((id, locked_out)) = self.held.apply.take()
                    && confirm
                {
                    self.forget_imported();
                    self.apply(id, locked_out);
                    self.refresh_library();
                }
            }
            Asking::Edit | Asking::Template => {
                let held = if asking == Asking::Template {
                    self.held.template.take()
                } else {
                    self.held.edit.take()
                };
                let Some(waiting) = held else {
                    return;
                };
                if confirm {
                    self.editing.retain(|(tag, _)| *tag != waiting.tag);
                    self.forget_imported();
                    self.start_edit(waiting, true);
                    self.refresh_library();
                } else {
                    self.edit_dropped(&waiting);
                }
            }
            Asking::Block | Asking::Delete | Asking::Lock => {}
        }
    }

    /// Withdraws each question whose change no longer applies: the interrupted change's page has left, the preset to
    /// apply or to edit is gone, or (`connected` false) the daemon is not reached for an apply.
    pub(super) fn withdraw_gone(&mut self, guide: Option<Guide>, connected: Option<bool>) {
        if guide.is_some_and(|guide| guide != Guide::Interrupted)
            && self.held.settle.take().is_some()
        {
            self.withdraw_question(Asking::Settle);
        }
        let presets = &self.library.presets;
        let apply_gone = self
            .held
            .apply
            .as_ref()
            .is_some_and(|(id, _)| connected == Some(false) || presets.get(id).is_none());
        if apply_gone {
            self.held.apply = None;
            self.withdraw_question(Asking::Apply);
        }
        for asking in [Asking::Edit, Asking::Template] {
            let presets = &self.library.presets;
            let slot = if asking == Asking::Template {
                &mut self.held.template
            } else {
                &mut self.held.edit
            };
            if let Some(waiting) = slot.take_if(|waiting| presets.get(&waiting.preset).is_none()) {
                self.withdraw_question(asking);
                self.edit_dropped(&waiting);
            }
        }
    }
}
