//! The questions the session asks before a change (#365), as a frontend takes them: finished, with the change held
//! by the session until the frontend answers confirm or cancel.

use usbguard_gui_core::text::Question;
use usbguard_gui_session::{Asking, Event};

use crate::common::Frontend;

/// The question of `asking` the session asks, once it does, with the serial its answer gives back.
pub fn asked(app: &mut Frontend, asking: Asking) -> (u64, Question) {
    app.until(&format!("{asking:?}'s question"), |event| match event {
        Event::Asked {
            asking: asked,
            serial,
            question,
        } if *asked == asking => Some((*serial, question.clone())),
        _ => None,
    })
}

/// The user's answer to the question of `asking` asked with `serial`, from the dialog that shows it.
pub fn reply(app: &mut Frontend, asking: Asking, serial: u64, confirm: bool) {
    app.ui.mark();
    app.ui.session().answer(asking, serial, confirm);
}
