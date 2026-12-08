//! The questions the session asks before a change (#365), as a frontend takes them: finished, with the change held
//! by the session until the frontend answers confirm or cancel.

use usbguard_gui_core::text::Question;
use usbguard_gui_session::{Asking, Event};

use crate::common::Frontend;

/// The question of `asking` the session asks, once it does.
pub fn asked(app: &mut Frontend, asking: Asking) -> Question {
    app.until(&format!("{asking:?}'s question"), |event| match event {
        Event::Asked {
            asking: asked,
            question,
        } if *asked == asking => Some(question.clone()),
        _ => None,
    })
}

/// The user's answer to the open question of `asking`, from the dialog that shows it.
pub fn reply(app: &mut Frontend, asking: Asking, confirm: bool) {
    app.ui.mark();
    app.ui.session().answer(asking, confirm);
}
