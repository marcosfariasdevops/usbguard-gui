//! The Helper's bookkeeping the preset objects ask for (ADR 0025), through the session, which reads
//! the Helper's state and hands it out (`usbguard_gui_session::Event::Helper`).

use std::sync::Mutex;

use usbguard_gui_session::Session;

use crate::session;

/// What the app asks of the Helper.
pub enum Ask {
    /// Read its state again.
    Read,
    /// Make this saved preset the active one; the Helper checks that it equals the live policy.
    SetActivePreset(String),
}

/// The drafts made from the live policy (Save live as), which become the active preset once they
/// are saved: the Helper names only a saved preset.
static ADOPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The draft `id`, made from the live policy, is to be the active preset once it is saved.
pub fn adopt_when_saved(id: String) {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    ADOPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(id);
}

/// The draft `old` was saved as `new`: a draft of [`adopt_when_saved`] is named to the Helper,
/// which makes it active only if it still equals the live policy.
pub fn saved(old: &str, new: &str) {
    let mut adopt = ADOPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = adopt.len();
    adopt.retain(|id| id != old);
    if adopt.len() != before {
        drop(adopt);
        ask(Ask::SetActivePreset(new.to_owned()));
    }
}

/// Asks the Helper, through the session; nothing before the session starts.
pub fn ask(what: Ask) {
    match what {
        Ask::Read => session::with(Session::read_helper),
        Ask::SetActivePreset(id) => session::with(|session| session.set_active_preset(id)),
    }
}
