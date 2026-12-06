//! The active preset (#23) as a `QObject`: the session's active preset service (ADR 0025)
//! converted for the QML. Which preset is active, whether the live policy still equals it, the
//! review and the apply of a preset are the session's; this file converts and forwards.

use core::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QVariant};
use usbguard_gui_core::active::Review;
use usbguard_gui_session::{ActiveView, Answer, Event, PresetsEvent};

use crate::keys;
use crate::session;
use crate::text as words;
use crate::variant::{list, list_of};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The active preset, as the Helper keeps it. `activeId` and `activeName` are empty when
        /// there is none: without the Helper, or when the preset cannot be read. `status` is
        /// `none`, `unknown` (the live rules are not known now), `active` or `modified`.
        /// `offerSave`: there is no active preset and no preset equals the live rules, so saving them
        /// as a preset is offered. `busy` is true while a review or an apply runs.
        ///
        /// The last review (`reviewDone`): `added`, `removed` and `moved` are rules, one per line,
        /// with their counts; `prompts` is how many password prompts applying costs (one with the
        /// helper); `lockout` names the input devices that would stop working, one per line;
        /// `heldHub`, `heldCondition` and `heldUnapplicable` name the devices the change leaves as
        /// they are, one per line, by reason (with `...Count`).
        ///
        /// `broad` is the broad rules the last review found among those the apply adds or moves,
        /// as a JS array of `{rule, kinds, live}`. `unreviewed` is the ids of the imported presets not applied
        /// since, one per line.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, active_id)]
        #[qproperty(QString, active_name)]
        #[qproperty(QString, status)]
        #[qproperty(bool, offer_save)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, added)]
        #[qproperty(QString, removed)]
        #[qproperty(QString, moved)]
        #[qproperty(i32, added_count)]
        #[qproperty(i32, removed_count)]
        #[qproperty(i32, moved_count)]
        #[qproperty(i32, prompts)]
        #[qproperty(QString, lockout)]
        #[qproperty(QString, held_hub)]
        #[qproperty(i32, held_hub_count)]
        #[qproperty(QString, held_condition)]
        #[qproperty(i32, held_condition_count)]
        #[qproperty(QString, held_unapplicable)]
        #[qproperty(i32, held_unapplicable_count)]
        #[qproperty(QVariant, broad)]
        #[qproperty(QString, unreviewed)]
        type ActivePreset = super::ActivePresetRust;

        /// A review ended: `key` is `ok`, `notFound`, `notSaved` (with the helper's store, a draft
        /// never saved: only a saved preset is applied, ADR 0020), `unparsed`, `paused`, `denied`,
        /// `notRunning` or `error`. `text` says what went wrong, empty for `ok`.
        #[qsignal]
        fn review_done(self: Pin<&mut ActivePreset>, id: &QString, key: &QString, text: &QString);

        /// An apply ended: `key` is `done`, as `reviewDone`, `lockout` (`names`, one per line),
        /// `pending`, `journal` or `rejected`. `unfinished`: some writes went through and the change is left to settle
        /// on the interrupted-change page. `text` says what happened, empty for `lockout`.
        #[qsignal]
        fn apply_done(
            self: Pin<&mut ActivePreset>,
            id: &QString,
            key: &QString,
            names: &QString,
            unfinished: bool,
            text: &QString,
        );

        /// A save ended: `action` is `saveInto` or `saveAs`; `key` is empty when it was made, else
        /// `notFound`, `emptyName`, `invalidName`, `nameTaken` or `unwritable`. `text` says what happened.
        #[qsignal]
        fn saved(self: Pin<&mut ActivePreset>, action: &QString, key: &QString, text: &QString);

        /// What applying the preset would do, from reads only; answered by `reviewDone`.
        #[qinvokable]
        fn review(self: Pin<&mut ActivePreset>, id: &QString);

        /// Moves the live policy to the preset; `confirmed`: the user saw the lock-out. Answered by
        /// `applyDone`.
        #[qinvokable]
        fn apply(self: Pin<&mut ActivePreset>, id: &QString, confirmed: bool);

        /// Save into preset: the active preset's rules become the live ones.
        #[qinvokable]
        fn save_into_preset(self: Pin<&mut ActivePreset>);

        /// Makes a preset of the live rules, which becomes the active one.
        #[qinvokable]
        fn save_live_as(self: Pin<&mut ActivePreset>, name: &QString);
    }

    impl cxx_qt::Threading for ActivePreset {}
    impl cxx_qt::Initialize for ActivePreset {}
}

pub struct ActivePresetRust {
    active_id: QString,
    active_name: QString,
    status: QString,
    offer_save: bool,
    busy: bool,
    added: QString,
    removed: QString,
    moved: QString,
    added_count: i32,
    removed_count: i32,
    moved_count: i32,
    prompts: i32,
    lockout: QString,
    held_hub: QString,
    held_hub_count: i32,
    held_condition: QString,
    held_condition_count: i32,
    held_unapplicable: QString,
    held_unapplicable_count: i32,
    broad: QVariant,
    unreviewed: QString,
}

impl Default for ActivePresetRust {
    fn default() -> Self {
        Self {
            active_id: QString::default(),
            active_name: QString::default(),
            status: QString::from("none"),
            offer_save: false,
            busy: false,
            added: QString::default(),
            removed: QString::default(),
            moved: QString::default(),
            added_count: 0,
            removed_count: 0,
            moved_count: 0,
            prompts: 0,
            lockout: QString::default(),
            held_hub: QString::default(),
            held_hub_count: 0,
            held_condition: QString::default(),
            held_condition_count: 0,
            held_unapplicable: QString::default(),
            held_unapplicable_count: 0,
            broad: list(std::iter::empty()),
            unreviewed: QString::default(),
        }
    }
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn lines(items: &[String]) -> QString {
    QString::from(items.join("\n").as_str())
}

/// What to tell of an answer, in words; empty when there is nothing to tell.
fn said(answer: &Answer) -> QString {
    QString::from(
        answer
            .message
            .as_ref()
            .map_or_else(String::new, words::show)
            .as_str(),
    )
}

impl ffi::ActivePreset {
    /// Shows the active preset and its status as the session gives them.
    fn show(mut self: Pin<&mut Self>, view: &ActiveView) {
        let id = view.id.clone().unwrap_or_default();
        self.as_mut().set_active_id(QString::from(id.as_str()));
        self.as_mut()
            .set_active_name(QString::from(view.name.as_str()));
        self.as_mut().set_status(QString::from(view.status.key()));
        self.as_mut().set_offer_save(view.offer_save);
        self.as_mut().set_busy(view.busy);
        self.set_unreviewed(lines(&view.unreviewed));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn review(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        session::with(|session| session.review_preset(id));
    }

    fn got_review(mut self: Pin<&mut Self>, id: &str, answer: &Answer, review: Option<&Review>) {
        if let Some(review) = review {
            let diff = &review.diff;
            self.as_mut().set_added(lines(&diff.added));
            self.as_mut().set_removed(lines(&diff.removed));
            self.as_mut().set_moved(lines(&diff.moved));
            self.as_mut().set_added_count(count(diff.added.len()));
            self.as_mut().set_removed_count(count(diff.removed.len()));
            self.as_mut().set_moved_count(count(diff.moved.len()));
            self.as_mut().set_prompts(count(review.prompts));
            self.as_mut().set_broad(list_of(&review.broad));
            self.as_mut()
                .set_lockout(lines(review.lockout.as_deref().unwrap_or_default()));
            let held = &review.held_back;
            self.as_mut().set_held_hub(lines(&held.hub));
            self.as_mut().set_held_hub_count(count(held.hub.len()));
            self.as_mut().set_held_condition(lines(&held.condition));
            self.as_mut()
                .set_held_condition_count(count(held.condition.len()));
            self.as_mut()
                .set_held_unapplicable(lines(&held.unapplicable));
            self.as_mut()
                .set_held_unapplicable_count(count(held.unapplicable.len()));
        }
        self.review_done(
            &QString::from(id),
            &QString::from(keys::answer(answer, "ok")),
            &said(answer),
        );
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn apply(self: Pin<&mut Self>, id: &QString, confirmed: bool) {
        let id = id.to_string();
        session::with(|session| session.apply_preset(id, confirmed));
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn save_into_preset(self: Pin<&mut Self>) {
        session::with(usbguard_gui_session::Session::save_into_preset);
    }

    // why: a Qt invokable has to take self; the session it forwards to is the frontend's one
    #[expect(
        clippy::unused_self,
        reason = "a Qt invokable has to take self; the session it forwards to is the frontend's one"
    )]
    fn save_live_as(self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        session::with(|session| session.save_live_as(name));
    }

    /// Runs on the GUI thread: takes in one event of the session's.
    fn hear(mut self: Pin<&mut Self>, event: PresetsEvent) {
        match event {
            PresetsEvent::Active(view) => self.show(&view),
            PresetsEvent::Reviewed { id, answer, review } => {
                self.got_review(&id, &answer, review.as_deref());
            }
            PresetsEvent::Applied {
                id,
                answer,
                names,
                unfinished,
            } => self.as_mut().apply_done(
                &QString::from(id.as_str()),
                &QString::from(keys::answer(&answer, "done")),
                &lines(&names),
                unfinished,
                &said(&answer),
            ),
            PresetsEvent::ActiveSaved { into, answer } => self.saved(
                &QString::from(if into { "saveInto" } else { "saveAs" }),
                &QString::from(keys::answer(&answer, "")),
                &said(&answer),
            ),
            PresetsEvent::Library(_) | PresetsEvent::Done { .. } | PresetsEvent::Edited { .. } => {}
        }
    }
}

impl cxx_qt::Initialize for ffi::ActivePreset {
    fn initialize(self: Pin<&mut Self>) {
        let object = self.qt_thread();
        session::listen(move |event| {
            if let Event::Presets(
                event @ (PresetsEvent::Active(_)
                | PresetsEvent::Reviewed { .. }
                | PresetsEvent::Applied { .. }
                | PresetsEvent::ActiveSaved { .. }),
            ) = event
            {
                let event = event.clone();
                // why: a failed queue means the object is gone, and nobody is left to tell
                object.queue(move |object| object.hear(event)).ok();
            }
        });
    }
}
