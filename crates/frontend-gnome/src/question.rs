//! The session's questions (#365) as alert dialogs. Each comes finished (its title, its text, the word of the button
//! that makes the change and whether that change is risky); the dialog only answers confirm or cancel, and the page
//! that shows it closes it when the session withdraws it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use usbguard_gui_core::text::Question;
use usbguard_gui_session::Asking;

use crate::preset_review::alert;
use crate::{session, text};

/// A question on screen.
pub struct Open {
    pub dialog: adw::AlertDialog,
    /// Set when the page closed it: what it answers then goes nowhere.
    closed: Rc<Cell<bool>>,
}

/// Closes the question in `slot`, if one is open, so that it answers nothing.
pub fn close(slot: &RefCell<Option<Open>>) {
    if let Some(open) = slot.take() {
        open.closed.set(true);
        open.dialog.force_close();
    }
}

/// The dialog of `question`, which the session asked as `asking` with `serial`: a risky change is the destructive choice and Cancel
/// the default, any other the suggested default. The user's pick is the session's answer; `answered` runs first, so
/// the page can forget the dialog. A dialog the page closed ([`close`]) answers nothing.
pub fn dialog(
    asking: Asking,
    serial: u64,
    question: &Question,
    answered: impl Fn() + 'static,
) -> Open {
    let dialog = alert(
        &text::plain(&question.title),
        Some(&text::plain(&question.text)),
        "confirm",
        &text::show(&question.confirm),
        !question.risky,
    );
    let closed = Rc::new(Cell::new(false));
    let shut = Rc::clone(&closed);
    dialog.connect_response(None, move |_, response| {
        if shut.get() {
            return;
        }
        answered();
        let confirm = response == "confirm";
        session::with(|session| session.answer(asking, serial, confirm));
    });
    Open { dialog, closed }
}
