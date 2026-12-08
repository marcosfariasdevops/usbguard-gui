//! The questions the session thread asks and holds (#365): a Block, a rule's delete and Locked that may leave no
//! keyboard or mouse. Each is asked finished; the change waits here until the frontend answers, and is withdrawn when
//! its device or rule is gone or the daemon is lost.

use usbguard_gui_core::daemon::{DeviceHandle, RuleId};
use usbguard_gui_core::devices::Action;
use usbguard_gui_core::guard::Certainty;
use usbguard_gui_core::protection::Wanted;
use usbguard_gui_core::text::pages::{Page, devices};
use usbguard_gui_core::text::{Message, Question, RowText, RulePage};

use super::Inner;
use crate::Event;
use crate::question::{Asking, Serials};
use crate::window::Order;

/// The changes that wait for the answer to their question.
#[derive(Default)]
pub struct Held {
    /// The device action, its device and the device's label.
    block: Option<(DeviceHandle, Action, String)>,
    /// The rule to delete.
    delete: Option<RuleId>,
    /// Locked.
    lock: bool,
    serials: Serials,
}

impl Inner {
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

    /// The device action `action` on `handle`, whose row has `label`, may leave no keyboard or mouse: `names` would
    /// stop working.
    pub(super) fn ask_block(
        &mut self,
        (handle, action, label): (DeviceHandle, Action, String),
        certainty: Certainty,
        names: &[String],
    ) {
        let question =
            Message::block_lockout(certainty, RowText::device_in_sentence(&label), names);
        self.held.block = Some((handle, action, label));
        self.ask_question(Asking::Block, question);
    }

    /// Deleting the rule `id`, which a sentence names by `label`, may leave no keyboard or mouse.
    pub(super) fn ask_delete(
        &mut self,
        id: RuleId,
        label: &str,
        certainty: Certainty,
        names: &[String],
    ) {
        let rule = RowText::rule_in_sentence(label, RulePage::Rules);
        self.held.delete = Some(id);
        self.ask_question(
            Asking::Delete,
            Message::delete_lockout(certainty, rule, names),
        );
    }

    /// Locked would leave no keyboard or mouse that keeps working.
    pub(super) fn ask_lock(&mut self, names: &[String]) {
        self.held.lock = true;
        self.ask_question(Asking::Lock, Message::lock_lockout(names));
    }

    /// The user answered the question of `asking` asked with `serial`: `confirm` makes the change it held, confirmed;
    /// a Block cancelled is said in passing, since the device stays as it was. An answer to a question that is no
    /// longer open does nothing.
    pub(super) fn answer(&mut self, asking: Asking, serial: u64, confirm: bool) {
        if !self.held.serials.answers(asking, serial) {
            return;
        }
        match asking {
            Asking::Block => {
                let Some((handle, action, label)) = self.held.block.take() else {
                    return;
                };
                if confirm {
                    self.act(handle, action, true);
                } else {
                    let device = Box::new(RowText::device_in_sentence(&label));
                    self.order(Order::Say(Message::Page(Page::Devices(
                        devices::Page::NotBlocked { device },
                    ))));
                }
            }
            Asking::Delete => {
                if let Some(id) = self.held.delete.take()
                    && confirm
                {
                    self.remove_rule(id, true);
                }
            }
            Asking::Lock => {
                // someone answered, so a password prompt can be
                if std::mem::take(&mut self.held.lock) && confirm {
                    self.protect(Wanted::Locked, true, false);
                }
            }
            Asking::Settle | Asking::Apply | Asking::Edit | Asking::Template => {}
        }
    }

    /// Withdraws each question whose change no longer applies: the device or the rule is not listed any more, or the
    /// daemon is not reached.
    pub(super) fn withdraw_gone(&mut self) {
        let device_gone = self
            .held
            .block
            .as_ref()
            .is_some_and(|(handle, ..)| !self.rows.iter().any(|row| row.handle == *handle));
        if device_gone {
            self.held.block = None;
            self.withdraw_question(Asking::Block);
        }
        let rule_gone = self
            .held
            .delete
            .is_some_and(|id| !self.rule_rows.iter().any(|row| row.id == id));
        if rule_gone {
            self.held.delete = None;
            self.withdraw_question(Asking::Delete);
        }
        if self.held.lock && !self.connected {
            self.held.lock = false;
            self.withdraw_question(Asking::Lock);
        }
    }
}
