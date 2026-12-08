//! The session's questions (#365) for a page: before a change that may leave no keyboard or mouse, and Apply's review.
//! Each comes finished from the session (`Event::Asked`, with core's words in KDE's form); this object hands the QML
//! the one of its kind and forwards the user's answer. The session holds the change that waits and withdraws the
//! question when it no longer applies (`Event::Withdrawn`). A question no page claims, because the page that asked has
//! left or another page holds the kind, is answered cancelled by the object Main keeps as its `fallback`, so the
//! change does not wait for ever.

#![expect(
    clippy::unnecessary_box_returns,
    reason = "cxx-qt generates the boxed Rust struct of the QObject"
)]

use core::cell::RefCell;
use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use usbguard_gui_core::text::Question;
use usbguard_gui_session::{Asking, Event};

use crate::session;
use crate::text as words;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The session's question of one kind, `asking`: `block`, `delete`, `lock`, `settle`, `apply`, `edit` or
        /// `template` (set it once, from QML). `title`, `text` and `confirm` (the word of the button that makes the
        /// change) are the last one asked, finished; `risky` whether the change may leave no keyboard or mouse. A
        /// `fallback` shows nothing: it answers cancel to a question of its kind no page claimed (`claim`).
        #[qobject]
        #[qml_element]
        #[qproperty(QString, asking)]
        #[qproperty(QString, title)]
        #[qproperty(QString, text)]
        #[qproperty(QString, confirm)]
        #[qproperty(bool, risky)]
        #[qproperty(bool, fallback)]
        type SessionQuestion = super::SessionQuestionRust;

        /// The session asked a question of this kind; the properties hold it.
        #[qsignal]
        fn asked(self: Pin<&mut SessionQuestion>);

        /// The session took the question back: it no longer applies, and an answer would go nowhere.
        #[qsignal]
        fn withdrawn(self: Pin<&mut SessionQuestion>);

        /// The user's answer to the last question asked: `confirm` makes the change, as asked; otherwise it is
        /// dropped. The session takes no answer to a question asked again or withdrawn since.
        #[qinvokable]
        fn answer(self: &SessionQuestion, confirm: bool);

        /// The page shows the question just asked (from `asked`): the fallback leaves it to the page.
        #[qinvokable]
        fn claim(self: &SessionQuestion);
    }

    impl cxx_qt::Initialize for SessionQuestion {}
    impl cxx_qt::Threading for SessionQuestion {}
}

#[derive(Default)]
pub struct SessionQuestionRust {
    asking: QString,
    title: QString,
    text: QString,
    confirm: QString,
    risky: bool,
    fallback: bool,
    /// The serial of the last question asked, which the answer gives back.
    serial: u64,
}

thread_local! {
    /// The questions a page claimed, by kind: the serial of the last one of each.
    static CLAIMED: RefCell<Vec<(Asking, u64)>> = const { RefCell::new(Vec::new()) };
}

/// Runs on the GUI thread once every page heard the question `serial` of `asking`: answers it cancelled when no page
/// claimed it.
fn unclaimed(asking: Asking, serial: u64) {
    let shown = CLAIMED.with(|claimed| claimed.borrow().contains(&(asking, serial)));
    if !shown {
        log::info!("no page shows the {asking:?} question: answered cancelled");
        session::with(|session| session.answer(asking, serial, false));
    }
}

/// The kind of question named `name`, as the QML names it.
fn asking_named(name: &str) -> Option<Asking> {
    Some(match name {
        "block" => Asking::Block,
        "delete" => Asking::Delete,
        "lock" => Asking::Lock,
        "settle" => Asking::Settle,
        "apply" => Asking::Apply,
        "edit" => Asking::Edit,
        "template" => Asking::Template,
        _ => return None,
    })
}

impl ffi::SessionQuestion {
    fn kind(&self) -> Option<Asking> {
        asking_named(&self.rust().asking.to_string())
    }

    fn answer(&self, confirm: bool) {
        let Some(asking) = self.kind() else {
            // why: the QML names the kinds above, so this is a mismatch between a page and the bridge
            log::error!(
                "a page answered a question there is no kind of: {}",
                self.rust().asking
            );
            return;
        };
        let serial = self.rust().serial;
        session::with(|session| session.answer(asking, serial, confirm));
    }

    fn claim(&self) {
        if let Some(asking) = self.kind() {
            let serial = self.rust().serial;
            CLAIMED.with(|claimed| {
                let mut claimed = claimed.borrow_mut();
                claimed.retain(|(kind, _)| *kind != asking);
                claimed.push((asking, serial));
            });
        }
    }

    /// Runs on the GUI thread: one question asked (with its serial) or withdrawn.
    fn hear(mut self: Pin<&mut Self>, asking: Asking, asked: Option<(u64, &Question)>) {
        if self.kind() != Some(asking) {
            return;
        }
        let Some((serial, question)) = asked else {
            if !self.rust().fallback {
                self.withdrawn();
            }
            return;
        };
        self.as_mut().rust_mut().serial = serial;
        if self.rust().fallback {
            // the pages hear the question after this object, whose listener Main made first: their turns are queued
            // already, so a check queued now runs once each has heard it and could claim it
            // why: a failed queue means the object is gone, and with it the window
            let object = self.qt_thread();
            object.queue(move |_| unclaimed(asking, serial)).ok();
            return;
        }
        let say = |message| QString::from(words::show(message).as_str());
        self.as_mut().set_title(say(&question.title));
        self.as_mut().set_text(say(&question.text));
        self.as_mut().set_confirm(say(&question.confirm));
        self.as_mut().set_risky(question.risky);
        self.asked();
    }
}

impl cxx_qt::Initialize for ffi::SessionQuestion {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            let (asking, asked) = match event {
                Event::Asked {
                    asking,
                    serial,
                    question,
                } => (*asking, Some((*serial, question.clone()))),
                Event::Withdrawn(asking) => (*asking, None),
                _ => return,
            };
            // why: a failed queue means the object is gone, and nobody is left to ask
            object
                .queue(move |object| {
                    object.hear(asking, asked.as_ref().map(|(serial, q)| (*serial, q)));
                })
                .ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_the_name_the_qml_gives_it() {
        for (name, asking) in [
            ("block", Asking::Block),
            ("delete", Asking::Delete),
            ("lock", Asking::Lock),
            ("settle", Asking::Settle),
            ("apply", Asking::Apply),
            ("edit", Asking::Edit),
            ("template", Asking::Template),
        ] {
            assert_eq!(asking_named(name), Some(asking));
        }
        assert_eq!(asking_named("nonsense"), None);
    }
}
