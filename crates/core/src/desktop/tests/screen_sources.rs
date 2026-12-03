//! The screen lock sources of ADR 0029 on fake desktops: a session bus with the savers and the portal,
//! and a system bus with logind.

use futures_executor::block_on;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use zbus::Connection;

use super::fake::{APP, Desk, OWNER, Refusal, SESSION, STRANGER, State, within};
use crate::desktop::screen::{self, Screen, portal_offered};

const SAVER: &str = "org.freedesktop.ScreenSaver";
const SAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
const GNOME: &str = "org.gnome.ScreenSaver";
const GNOME_PATH: &str = "/org/gnome/ScreenSaver";
const LOGIND: &str = "org.freedesktop.login1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";

/// A session bus and a system bus, with the app following the screen lock on them.
struct Rig {
    session: Desk,
    system: Desk,
    _conn: Connection,
    _system_conn: Connection,
    /// What came while the hint was being read, before a test asked.
    pending: std::collections::VecDeque<Screen>,
    screen: BoxStream<'static, Screen>,
}

impl Rig {
    /// The app on the desktops `session` and `system` describe.
    async fn new(session: State, system: State) -> Self {
        let hint_follows = system.hint.is_some() && system.refusal != Refusal::LogindRefuses;
        let (session, conn) = Desk::serve(session).await;
        let (system, system_conn) = Desk::serve(system).await;
        let screen = screen::follow(&conn, Some(&system_conn), false, None).await;
        let mut rig = Self {
            session,
            system,
            _conn: conn,
            _system_conn: system_conn,
            pending: std::collections::VecDeque::new(),
            screen,
        };
        if hint_follows {
            rig.read_hint().await;
        }
        rig
    }

    /// Takes what comes until the hint, which is read in the background as the stream is polled,
    /// is read and nothing more comes: it is listened to by then.
    async fn read_hint(&mut self) {
        within(async {
            loop {
                let more = crate::desktop::within(
                    std::time::Duration::from_millis(100),
                    self.screen.next(),
                )
                .await;
                match more {
                    Some(Some(item)) => self.pending.push_back(item),
                    _ if self.system.state().reads > 0 => break,
                    _ => {}
                }
            }
        })
        .await;
    }

    /// Whether anything comes within a moment.
    async fn quiet(&mut self) -> bool {
        self.pending.is_empty()
            && crate::desktop::within(std::time::Duration::from_millis(300), self.screen.next())
                .await
                .is_none()
    }

    async fn next(&mut self) -> Screen {
        if let Some(item) = self.pending.pop_front() {
            return item;
        }
        within(self.screen.next()).await.expect("the stream ended")
    }

    /// What the start says: whether a locker is evidenced and whether the screen is locked.
    async fn start(&mut self) -> (bool, bool) {
        let Screen::Available(available) = self.next().await else {
            panic!("availability comes first");
        };
        let Screen::Locked(locked) = self.next().await else {
            panic!("the lock comes second");
        };
        (available, locked)
    }

    /// logind's owner says the hint is `locked` now.
    async fn hint(&self, sender: &str, locked: bool) {
        self.hint_at(sender, SESSION, locked).await;
    }

    /// `sender` says the hint of the session at `path` is `locked` now.
    async fn hint_at(&self, sender: &str, path: &str, locked: bool) {
        let changed =
            std::collections::HashMap::from([("LockedHint", zbus::Variant::from(locked))]);
        let none: Vec<&str> = Vec::new();
        self.system
            .signal(
                sender,
                path,
                PROPERTIES,
                "PropertiesChanged",
                &(SESSION_INTERFACE, changed, none),
            )
            .await;
    }

    async fn saver(&self, sender: &str, locked: bool) {
        self.session
            .signal(sender, SAVER_PATH, SAVER, "ActiveChanged", &(locked,))
            .await;
    }
}

/// A Plasma-like session bus: only `org.freedesktop.ScreenSaver`, which answers.
fn plasma() -> State {
    State {
        absent: vec![GNOME.to_owned()],
        ..State::default()
    }
}

/// A GNOME-like session bus: `org.gnome.ScreenSaver`, and an inhibit-only `org.freedesktop.ScreenSaver`.
fn gnome() -> State {
    State {
        refusal: Refusal::SaverInhibitOnly,
        ..State::default()
    }
}

/// A COSMIC-like session bus: an inhibit-only `org.freedesktop.ScreenSaver` and no GNOME name.
fn cosmic() -> State {
    State {
        refusal: Refusal::SaverInhibitOnly,
        absent: vec![GNOME.to_owned()],
        ..State::default()
    }
}

fn hint(locked: bool) -> State {
    State {
        hint: Some(locked),
        ..State::default()
    }
}

#[test]
fn a_properties_changed_counts_only_from_loginds_owner() {
    block_on(async {
        let mut rig = Rig::new(gnome(), hint(false)).await;
        assert_eq!(rig.start().await, (true, false));
        // another process of the session sends it to the app, then logind does
        rig.hint(STRANGER, true).await;
        rig.hint(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
        rig.hint(STRANGER, false).await;
        rig.hint(OWNER, false).await;
        assert_eq!(rig.next().await, Screen::Locked(false));
    });
}

#[test]
fn a_hint_changed_of_another_interface_is_not_the_hint() {
    block_on(async {
        let mut rig = Rig::new(gnome(), hint(false)).await;
        assert_eq!(rig.start().await, (true, false));
        let changed = std::collections::HashMap::from([("LockedHint", zbus::Variant::from(true))]);
        let none: Vec<&str> = Vec::new();
        rig.system
            .signal(
                OWNER,
                SESSION,
                PROPERTIES,
                "PropertiesChanged",
                &("org.freedesktop.login1.Seat", changed, none),
            )
            .await;
        rig.hint(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_hint_told_as_changed_is_read_again() {
    block_on(async {
        let mut rig = Rig::new(gnome(), hint(false)).await;
        assert_eq!(rig.start().await, (true, false));
        rig.system.state().hint = Some(true);
        let none: std::collections::HashMap<&str, zbus::Variant<'_>> =
            std::collections::HashMap::new();
        rig.system
            .signal(
                OWNER,
                SESSION,
                PROPERTIES,
                "PropertiesChanged",
                &(SESSION_INTERFACE, none, vec!["LockedHint"]),
            )
            .await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_source_that_loses_its_owner_keeps_its_state_until_the_name_returns() {
    block_on(async {
        let state = State {
            locked: true,
            ..plasma()
        };
        let mut rig = Rig::new(state, State::default()).await;
        assert_eq!(rig.start().await, (true, true));
        rig.session.owner_changed(SAVER, "").await;
        // no locker is evidenced now, and the lock is not dropped
        assert_eq!(rig.next().await, Screen::Available(false));
        rig.session.state().locked = false;
        let next = ":1.50";
        rig.session.owner_changed(SAVER, next).await;
        // the new owner is asked afresh
        assert_eq!(rig.next().await, Screen::Available(true));
        assert_eq!(rig.next().await, Screen::Locked(false));
        rig.saver(OWNER, true).await;
        rig.saver(next, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn gnomes_saver_that_loses_its_owner_keeps_its_state_too() {
    block_on(async {
        let state = State {
            gnome_locked: true,
            ..gnome()
        };
        let mut rig = Rig::new(state, State::default()).await;
        assert_eq!(rig.start().await, (true, true));
        rig.session.owner_changed(GNOME, "").await;
        assert_eq!(rig.next().await, Screen::Available(false));
        rig.session.state().gnome_locked = false;
        rig.session.owner_changed(GNOME, ":1.50").await;
        assert_eq!(rig.next().await, Screen::Available(true));
        assert_eq!(rig.next().await, Screen::Locked(false));
        rig.session
            .signal(":1.50", GNOME_PATH, GNOME, "ActiveChanged", &(true,))
            .await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn logind_that_loses_its_owner_keeps_the_hint_until_it_returns() {
    block_on(async {
        let mut rig = Rig::new(gnome(), hint(true)).await;
        assert_eq!(rig.start().await, (true, false));
        // the hint is read in the background
        assert_eq!(rig.next().await, Screen::Locked(true));
        rig.system.owner_changed(LOGIND, "").await;
        // the lock is not dropped with its source
        assert!(rig.quiet().await);
        rig.system.state().hint = Some(false);
        // asked again when logind is back
        rig.system.owner_changed(LOGIND, ":1.50").await;
        assert_eq!(rig.next().await, Screen::Locked(false));
        rig.hint(OWNER, true).await;
        rig.hint(":1.50", true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_hint_of_another_session_is_not_the_hint() {
    block_on(async {
        let mut rig = Rig::new(gnome(), hint(false)).await;
        assert_eq!(rig.start().await, (true, false));
        // the `auto` path is an alias, and another session's lock is not this one's
        rig.hint_at(OWNER, "/org/freedesktop/login1/session/auto", true)
            .await;
        rig.hint_at(OWNER, "/org/freedesktop/login1/session/_99", true)
            .await;
        rig.hint(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_saver_that_returns_and_cannot_answer_keeps_its_lock() {
    block_on(async {
        let state = State {
            locked: true,
            ..plasma()
        };
        let mut rig = Rig::new(state, State::default()).await;
        assert_eq!(rig.start().await, (true, true));
        rig.session.owner_changed(SAVER, "").await;
        assert_eq!(rig.next().await, Screen::Available(false));
        // the new owner does not answer yet: nothing is learned, and the lock stays
        rig.session.state().refusal = Refusal::SaverBroken;
        let next = ":1.50";
        rig.session.owner_changed(SAVER, next).await;
        assert!(rig.quiet().await);
        // an answer is what drops it
        rig.session.state().refusal = Refusal::Nothing;
        rig.session
            .signal(next, SAVER_PATH, SAVER, "ActiveChanged", &(false,))
            .await;
        assert_eq!(rig.next().await, Screen::Available(true));
        assert_eq!(rig.next().await, Screen::Locked(false));
    });
}

#[test]
fn a_saver_that_returns_inhibit_only_is_no_locker() {
    block_on(async {
        let mut rig = Rig::new(plasma(), State::default()).await;
        assert_eq!(rig.start().await, (true, false));
        rig.session.owner_changed(SAVER, "").await;
        assert_eq!(rig.next().await, Screen::Available(false));
        rig.session.state().refusal = Refusal::SaverInhibitOnly;
        rig.session.owner_changed(SAVER, ":1.50").await;
        assert!(rig.quiet().await);
    });
}

#[test]
fn a_hint_forged_false_does_not_unlock_while_another_source_says_locked() {
    block_on(async {
        let state = State {
            locked: true,
            ..plasma()
        };
        let mut rig = Rig::new(state, hint(true)).await;
        assert_eq!(rig.start().await, (true, true));
        // any process of the session may set the hint, and logind then says so
        rig.hint(OWNER, false).await;
        rig.saver(OWNER, false).await;
        assert_eq!(rig.next().await, Screen::Locked(false));
        rig.hint(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
        rig.saver(OWNER, true).await;
        rig.hint(OWNER, false).await;
        rig.saver(OWNER, false).await;
        assert_eq!(rig.next().await, Screen::Locked(false));
    });
}

#[test]
fn the_earliest_of_the_sources_locks_and_the_last_to_say_unlocked_unlocks() {
    block_on(async {
        let mut rig = Rig::new(plasma(), hint(false)).await;
        assert_eq!(rig.start().await, (true, false));
        rig.hint(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
        rig.saver(OWNER, true).await;
        rig.hint(OWNER, false).await;
        rig.saver(OWNER, false).await;
        assert_eq!(rig.next().await, Screen::Locked(false));
    });
}

#[test]
fn a_hint_with_no_locker_evidenced_is_not_a_lock_and_the_setting_is_unavailable() {
    block_on(async {
        let mut rig = Rig::new(cosmic(), hint(true)).await;
        assert_eq!(rig.start().await, (false, false));
        rig.hint(OWNER, false).await;
        rig.hint(OWNER, true).await;
        // a locker comes: the hint counts from then on
        rig.session.owner_changed(GNOME, ":1.50").await;
        assert_eq!(rig.next().await, Screen::Available(true));
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_cosmic_like_bus_is_unavailable_with_the_hint_alone() {
    block_on(async {
        let mut rig = Rig::new(cosmic(), hint(false)).await;
        assert_eq!(rig.start().await, (false, false));
    });
}

#[test]
fn evidence_that_comes_and_goes_after_the_start_changes_the_availability() {
    block_on(async {
        let mut rig = Rig::new(cosmic(), State::default()).await;
        assert_eq!(rig.start().await, (false, false));
        rig.session.owner_changed(GNOME, ":1.50").await;
        assert_eq!(rig.next().await, Screen::Available(true));
        rig.session.owner_changed(GNOME, "").await;
        assert_eq!(rig.next().await, Screen::Available(false));
        // the screen saver starts to answer: asked when its name changes hands
        rig.session.state().refusal = Refusal::Nothing;
        rig.session.owner_changed(SAVER, ":1.51").await;
        assert_eq!(rig.next().await, Screen::Available(true));
    });
}

#[test]
fn a_logind_that_refuses_is_an_absent_source_and_the_others_still_work() {
    block_on(async {
        let system = State {
            refusal: Refusal::LogindRefuses,
            ..hint(true)
        };
        let mut rig = Rig::new(plasma(), system).await;
        assert_eq!(rig.start().await, (true, false));
        rig.saver(OWNER, true).await;
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn a_logind_without_the_property_is_an_absent_source() {
    block_on(async {
        let system = State {
            hint: None,
            ..State::default()
        };
        let mut rig = Rig::new(plasma(), system).await;
        assert_eq!(rig.start().await, (true, false));
    });
}

#[test]
fn with_no_system_bus_the_savers_still_work() {
    block_on(async {
        let (session, conn) = Desk::serve(plasma()).await;
        let mut locks = screen::follow(&conn, None, false, None).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(false)));
        session
            .signal(OWNER, SAVER_PATH, SAVER, "ActiveChanged", &(true,))
            .await;
        assert_eq!(within(locks.next()).await, Some(Screen::Locked(true)));
    });
}

#[test]
fn the_session_is_found_through_the_auto_one_when_the_process_is_not_known() {
    block_on(async {
        let system = State {
            refusal: Refusal::LogindKnowsNoProcess,
            ..hint(true)
        };
        let mut rig = Rig::new(gnome(), system).await;
        assert_eq!(rig.start().await, (true, false));
        assert_eq!(rig.next().await, Screen::Locked(true));
    });
}

#[test]
fn the_savers_that_a_desktop_serves_are_the_ones_listened_to() {
    block_on(async {
        // GNOME: its name says the lock, the freedesktop one is inhibit-only
        let state = State {
            gnome_locked: true,
            ..gnome()
        };
        let mut rig = Rig::new(state, State::default()).await;
        assert_eq!(rig.start().await, (true, true));
        // another process sends the GNOME name's signal
        rig.session
            .signal(STRANGER, GNOME_PATH, GNOME, "ActiveChanged", &(false,))
            .await;
        rig.session
            .signal(OWNER, GNOME_PATH, GNOME, "ActiveChanged", &(false,))
            .await;
        assert_eq!(rig.next().await, Screen::Locked(false));
    });
}

#[test]
fn the_portal_is_offered_on_the_desktops_that_report_the_lock_through_it() {
    let offered = |current| portal_offered(current);
    assert!(offered(Some("KDE")));
    assert!(offered(Some("GNOME")));
    assert!(offered(Some("ubuntu:GNOME")));
    assert!(offered(Some("gnome")));
    assert!(offered(Some("kde")));
    assert!(!offered(Some("X-Cinnamon")));
    assert!(!offered(Some("COSMIC")));
    assert!(!offered(Some("")));
    assert!(!offered(None));
    // a token is not a part of one
    assert!(!offered(Some("GNOME-Classic-ish")));
}

#[test]
fn in_the_sandbox_the_monitor_is_used_where_it_is_offered() {
    block_on(async {
        let (desk, conn) = Desk::serve(State::default()).await;
        let offered = portal_offered(Some("ubuntu:GNOME"));
        let mut locks = screen::portal_screen(&conn, Some(APP), offered).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(true)));
        let token = desk.state().monitors[0].clone();
        assert_eq!(token, "usbguard_gui_monitor");
    });
}

#[test]
fn in_the_sandbox_on_another_desktop_the_setting_is_unavailable_and_no_monitor_is_made() {
    block_on(async {
        for current in [Some("COSMIC"), Some("X-Cinnamon"), Some(""), None] {
            let (desk, conn) = Desk::serve(State::default()).await;
            let offered = portal_offered(current);
            let mut locks = screen::portal_screen(&conn, Some(APP), offered).await;
            assert_eq!(within(locks.next()).await, Some(Screen::Available(false)));
            assert!(desk.state().monitors.is_empty(), "{current:?}");
        }
    });
}

#[test]
fn a_monitor_that_cannot_be_made_makes_the_setting_unavailable() {
    block_on(async {
        let state = State {
            refusal: Refusal::Monitor,
            ..State::default()
        };
        let (_desk, conn) = Desk::serve(state).await;
        let mut locks = screen::portal_screen(&conn, Some(APP), true).await;
        assert_eq!(within(locks.next()).await, Some(Screen::Available(false)));
    });
}
