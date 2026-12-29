//! The Paused hold and the active preset (ADR 0025): the hold's file, the deadline, a stale hold,
//! `ReadState`, the screen lock, settling, and the active preset set and cleared.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;

use super::*;
use crate::daemon::{Failure, PluggedDevice};
use crate::presets::{PresetStore, parse_rules};
use crate::protect::keep::{self, Verdict, judge};
use crate::protection::{Hold, Values, hold_for};

const SENDER: (&str, bool) = (":1.5", true);
const KEYBOARD: &str = "allow id 046d:c31c name \"USB Keyboard\"";

/// A daemon with a clock and a timer the test sets and reads.
#[derive(Clone)]
struct Timed {
    daemon: FakeDaemon,
    now: Arc<Mutex<u64>>,
    /// The deadline and the length of the scheduled timer.
    timer: Arc<Mutex<Option<(u64, u64)>>>,
    systemd: bool,
    session_alive: Arc<Mutex<bool>>,
    /// Every schedule from now on fails, as when systemd refuses the timer.
    refuse_timer: Arc<Mutex<bool>>,
}

impl Timed {
    fn new() -> Self {
        Self {
            daemon: FakeDaemon::new(),
            now: Arc::new(Mutex::new(1_000)),
            timer: Arc::default(),
            systemd: true,
            session_alive: Arc::new(Mutex::new(true)),
            refuse_timer: Arc::default(),
        }
    }

    fn at(&self, now: u64) {
        *self.now.lock().unwrap() = now;
    }

    fn timer(&self) -> Option<(u64, u64)> {
        *self.timer.lock().unwrap()
    }

    fn values(&self) -> Values {
        let inserted = match block_on(
            self.daemon
                .get_parameter(ParameterName::InsertedDevicePolicy),
        )
        .unwrap()
        {
            Parameter::InsertedDevicePolicy(p) => p,
            Parameter::ImplicitPolicyTarget(_) => unreachable!(),
        };
        let implicit = match block_on(
            self.daemon
                .get_parameter(ParameterName::ImplicitPolicyTarget),
        )
        .unwrap()
        {
            Parameter::ImplicitPolicyTarget(t) => t,
            Parameter::InsertedDevicePolicy(_) => unreachable!(),
        };
        Values { inserted, implicit }
    }

    fn set(&self, change: Parameter) {
        block_on(self.daemon.set_parameter(change)).unwrap();
    }
}

impl Reach for Timed {
    type Daemon = FakeDaemon;

    fn daemon(&self) -> impl Future<Output = Result<FakeDaemon>> {
        std::future::ready(Ok(self.daemon.clone()))
    }

    fn configured(&self) -> Configured {
        Configured::DEFAULT
    }

    fn now(&self) -> u64 {
        *self.now.lock().unwrap()
    }

    fn can_schedule(&self) -> bool {
        self.systemd
    }

    fn schedule(&self, deadline: u64, length: u64) -> impl Future<Output = Result<()>> {
        // as systemd's: the old timer is stopped first
        let mut timer = self.timer.lock().unwrap();
        *timer = None;
        if *self.refuse_timer.lock().unwrap() {
            return std::future::ready(Err(Error::Other("no timer".to_owned())));
        }
        *timer = Some((deadline, length));
        std::future::ready(Ok(()))
    }

    fn logout_session(&self, _: &str) -> impl Future<Output = Result<String>> {
        std::future::ready(if *self.session_alive.lock().unwrap() {
            Ok("session-test:123".to_owned())
        } else {
            Err(Error::Refused("session missing".to_owned()))
        })
    }

    fn session_alive(&self, session: &str) -> impl Future<Output = bool> {
        std::future::ready(session == "session-test:123" && *self.session_alive.lock().unwrap())
    }

    async fn schedule_logout(&self) -> Result<()> {
        self.schedule(0, 2).await
    }

    fn unschedule(&self) -> impl Future<Output = Result<()>> {
        *self.timer.lock().unwrap() = None;
        std::future::ready(Ok(()))
    }
}

/// The Helper's two directories under the system's temporary directory, owned by whoever runs the
/// test (it stands in for root), removed when dropped.
struct Dirs(PathBuf);

impl Dirs {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-helper-keep-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn owner(&self) -> u32 {
        fs::metadata(&self.0).unwrap().uid()
    }

    fn run(&self) -> PathBuf {
        self.0.join("run")
    }

    fn keeping(&self) -> Keeping {
        Keeping::new(self.run(), self.0.join("state"), self.owner())
    }

    fn store(&self) -> PresetStore {
        PresetStore::new(self.0.join("state"), self.owner())
    }

    fn hold_text(&self) -> Option<String> {
        fs::read_to_string(self.run().join(HOLD_FILE)).ok()
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn baseline() -> Values {
    Values::DEFAULT
}

fn paused() -> Values {
    Values {
        implicit: DeviceTarget::Allow,
        ..baseline()
    }
}

fn pause_for(reach: &Timed, keeping: &Keeping, minutes: u32) -> Result<u64> {
    block_on(keep::pause(
        reach,
        &FakeAuthority::new(true),
        keeping,
        SENDER,
        minutes,
    ))
}

fn state(reach: &Timed, keeping: &Keeping) -> HelperState {
    block_on(keep::read_state(
        reach,
        &FakeAuthority::new(true),
        keeping,
        SENDER.0,
    ))
    .unwrap()
}

#[test]
fn a_hold_judged_against_the_daemon() {
    let hold = hold_for(baseline(), Some(2_000), false);
    assert_eq!(judge(&hold, paused(), 1_999), Verdict::Keep);
    assert_eq!(judge(&hold, paused(), 2_000), Verdict::End);
    // the daemon restarted from its configuration, or something else set the parameters
    assert_eq!(judge(&hold, baseline(), 1_500), Verdict::Drop);
    let locked = hold_for(baseline(), None, true);
    let on = baseline().with(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
    assert_eq!(judge(&locked, on, 5_000), Verdict::Keep);
    assert_eq!(judge(&locked, baseline(), 5_000), Verdict::Drop);
    let ended = Hold {
        ended: Some(1_000),
        ..hold_for(baseline(), None, false)
    };
    assert_eq!(judge(&ended, paused(), 5_000), Verdict::Keep);
    let nonsense = Hold {
        implicit: "allow".to_owned(),
        ..hold
    };
    assert_eq!(judge(&nonsense, paused(), 1_000), Verdict::Drop);
}

#[test]
fn the_end_goes_back_to_the_baseline_or_the_stricter_configured_value() {
    let reject = Configured {
        implicit: DeviceTarget::Reject,
        ..Configured::DEFAULT
    };
    assert_eq!(
        end_value(DeviceTarget::Block, Configured::DEFAULT),
        DeviceTarget::Block
    );
    assert_eq!(end_value(DeviceTarget::Block, reject), DeviceTarget::Reject);
    assert_eq!(
        end_value(DeviceTarget::Reject, Configured::DEFAULT),
        DeviceTarget::Reject
    );
}

#[test]
fn pause_writes_the_hold_schedules_the_timer_and_then_lets_unknown_devices_in() {
    let dirs = Dirs::new("pause");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let stick = reach
        .daemon
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    let authority = FakeAuthority::new(true);
    let until = block_on(keep::pause(&reach, &authority, &keeping, SENDER, 15)).unwrap();
    assert_eq!(until, 1_900);
    assert_eq!(reach.timer(), Some((1_900, 900)));
    assert_eq!(reach.values().implicit, DeviceTarget::Allow);
    let prompts = authority.prompts();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].0.action, PAUSE_ACTION);
    assert_eq!(prompts[0].0.get("minutes"), Some("15"));
    assert!(prompts[0].1, "the prompt may be shown");
    assert!(keeping.take_changed());
    let text = dirs.hold_text().unwrap();
    assert!(text.contains("version = 1"), "{text}");
    assert!(text.contains("paused-until = 1900"), "{text}");
    let read = state(&reach, &keeping);
    assert!(read.can_pause);
    let hold = read.hold.unwrap();
    assert_eq!(hold.present, vec![stick.0]);
    assert_eq!(
        (hold.inserted.as_str(), hold.implicit.as_str()),
        ("apply-policy", "block")
    );
    // root's alone
    let mode = |p: PathBuf| fs::metadata(p).unwrap().mode() & 0o777;
    assert_eq!(mode(dirs.run()), 0o700);
    assert_eq!(mode(dirs.run().join(HOLD_FILE)), 0o600);
}

#[test]
fn pause_refuses_another_length_before_polkit_and_without_systemd_before_the_prompt() {
    let dirs = Dirs::new("refuse");
    let keeping = dirs.keeping();
    let authority = FakeAuthority::new(true);
    let reach = Timed::new();
    let ten = block_on(keep::pause(&reach, &authority, &keeping, SENDER, 10));
    assert!(matches!(ten, Err(Error::Refused(_))), "{ten:?}");
    assert_eq!(authority.asked(), Vec::<String>::new());
    let without = Timed {
        systemd: false,
        ..Timed::new()
    };
    let refused = block_on(keep::pause(&without, &authority, &keeping, SENDER, 15));
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    assert_eq!(authority.prompts(), Vec::new());
    assert_eq!(without.values().implicit, DeviceTarget::Block);
    assert!(!state(&without, &keeping).can_pause);
}

#[test]
fn an_administrators_own_allow_is_not_paused_over() {
    let dirs = Dirs::new("admin");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    reach.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Allow));
    let authority = FakeAuthority::new(true);
    let refused = block_on(keep::pause(&reach, &authority, &keeping, SENDER, 15));
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    assert_eq!(authority.prompts(), Vec::new());
    assert_eq!(dirs.hold_text(), None);
}

#[test]
fn a_caller_polkit_would_never_allow_learns_nothing() {
    let dirs = Dirs::new("never");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    let before = dirs.hold_text();
    let no = FakeAuthority::refusing();
    let sender = SENDER.0;
    assert_eq!(
        block_on(keep::read_state(&reach, &no, &keeping, sender)),
        Err(Error::NotAuthorized)
    );
    assert_eq!(
        block_on(keep::pause(&reach, &no, &keeping, SENDER, 15)),
        Err(Error::NotAuthorized)
    );
    for result in [
        block_on(keep::end_paused(&reach, &no, &keeping, sender)),
        block_on(keep::lock_for_screen(&reach, &no, &keeping, sender)),
        block_on(keep::unlock_for_screen(&reach, &no, &keeping, sender)),
        block_on(keep::settle(&reach, &no, &keeping, sender)),
    ] {
        assert_eq!(result, Err(Error::NotAuthorized));
    }
    assert!(
        no.prompts()
            .iter()
            .all(|(d, _)| d.action == READ_STATE_ACTION)
    );
    assert_eq!(dirs.hold_text(), before);
    assert_eq!(reach.values().implicit, DeviceTarget::Allow);
}

#[test]
fn at_the_deadline_end_paused_goes_back_to_the_baseline_and_keeps_what_was_present() {
    let dirs = Dirs::new("deadline");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let stick = reach
        .daemon
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    pause_for(&reach, &keeping, 5).unwrap();
    reach.at(1_300);
    block_on(keep::end_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ))
    .unwrap();
    assert_eq!(reach.values(), baseline());
    assert_eq!(reach.timer(), None);
    let hold = state(&reach, &keeping).hold.unwrap();
    assert_eq!(hold.paused_until, None);
    assert_eq!(hold.ended, Some(1_300));
    assert_eq!(hold.present, vec![stick.0]);
    assert!(!hold.end_failed);
    // with no Paused left, another call succeeds and changes nothing
    keeping.take_changed();
    block_on(keep::end_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ))
    .unwrap();
    assert!(!keeping.take_changed());
}

#[test]
fn read_state_ends_a_paused_past_its_deadline_whoever_calls() {
    let dirs = Dirs::new("past");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 5).unwrap();
    reach.at(1_299);
    assert_eq!(
        state(&reach, &keeping).hold.unwrap().paused_until,
        Some(1_300)
    );
    reach.at(5_000);
    let hold = state(&reach, &keeping).hold.unwrap();
    assert_eq!(hold.ended, Some(5_000));
    assert_eq!(reach.values(), baseline());
}

#[test]
fn a_hold_the_daemon_has_left_is_dropped_and_nothing_is_set() {
    let dirs = Dirs::new("stale");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    // another tool sets the parameter, or the daemon restarted from its configuration
    reach.set(Parameter::ImplicitPolicyTarget(DeviceTarget::Reject));
    assert_eq!(state(&reach, &keeping).hold, None);
    assert_eq!(dirs.hold_text(), None);
    assert_eq!(reach.timer(), None);
    assert_eq!(reach.values().implicit, DeviceTarget::Reject);
}

#[test]
fn a_failed_end_is_noted_and_a_later_one_clears_it() {
    let dirs = Dirs::new("failed");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 5).unwrap();
    reach.at(1_300);
    reach
        .daemon
        .fail_next(Call::SetParameter, Failure::DaemonVanished);
    let failed = block_on(keep::end_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ));
    assert_eq!(failed, Err(Error::NotRunning));
    let hold = keeping.load().unwrap().unwrap();
    assert!(hold.end_failed);
    assert_eq!(hold.paused_until, Some(1_300));
    reach.daemon.start();
    block_on(keep::end_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ))
    .unwrap();
    let hold = keeping.load().unwrap();
    assert!(
        hold.as_ref().is_none_or(|h| !h.end_failed && !h.paused()),
        "{hold:?}"
    );
}

#[test]
fn a_new_pause_gives_a_new_deadline_and_keeps_the_list_and_the_baseline() {
    let dirs = Dirs::new("again");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let stick = reach
        .daemon
        .plug(PluggedDevice::new(0x2222, 0x0002, "Stick"));
    pause_for(&reach, &keeping, 5).unwrap();
    let _let_in = reach
        .daemon
        .plug(PluggedDevice::new(0x3333, 0x0003, "Let in"));
    reach.at(1_100);
    assert_eq!(pause_for(&reach, &keeping, 60), Ok(4_700));
    assert_eq!(reach.timer(), Some((4_700, 3_600)));
    let hold = keeping.load().unwrap().unwrap();
    assert_eq!(hold.present, vec![stick.0]);
    assert_eq!(hold.implicit, "block");
    // a Pause in the grace period after an end keeps the list too
    block_on(keep::end_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ))
    .unwrap();
    pause_for(&reach, &keeping, 15).unwrap();
    let hold = keeping.load().unwrap().unwrap();
    assert_eq!(hold.present, vec![stick.0]);
    assert_eq!(hold.ended, None);
}

#[test]
fn a_pause_that_cannot_be_set_puts_the_hold_and_the_timer_back() {
    let dirs = Dirs::new("unset");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    reach
        .daemon
        .fail_next(Call::SetParameter, Failure::PolkitDenied);
    assert_eq!(pause_for(&reach, &keeping, 15), Err(Error::NotAuthorized));
    assert_eq!(dirs.hold_text(), None);
    assert_eq!(reach.timer(), None);
    assert_eq!(reach.values(), baseline());
}

#[test]
fn settle_forgets_an_ended_hold_but_never_a_running_paused() {
    let dirs = Dirs::new("settle");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let yes = FakeAuthority::new(true);
    pause_for(&reach, &keeping, 15).unwrap();
    block_on(keep::settle(&reach, &yes, &keeping, "")).unwrap();
    assert!(keeping.load().unwrap().unwrap().paused());
    block_on(keep::end_paused(&reach, &yes, &keeping, "")).unwrap();
    block_on(keep::settle(&reach, &yes, &keeping, "")).unwrap();
    assert_eq!(dirs.hold_text(), None);
}

#[test]
fn set_parameter_on_implicit_ends_a_running_paused() {
    let dirs = Dirs::new("set");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    // judged by the daemon's values: while it still lets unknown devices in, Paused runs on
    block_on(keep::implicit_set(&reach, &keeping));
    assert!(keeping.load().unwrap().unwrap().paused());
    let change = Parameter::ImplicitPolicyTarget(DeviceTarget::Block);
    let yes = FakeAuthority::new(true);
    block_on(keep::set_implicit(&reach, &yes, &keeping, "", change)).unwrap();
    let hold = state(&reach, &keeping).hold.unwrap();
    assert_eq!(hold.ended, Some(1_000));
    assert_eq!(reach.timer(), None);
    // polkit's no changes nothing
    pause_for(&reach, &keeping, 15).unwrap();
    let no = FakeAuthority::refusing();
    assert_eq!(
        block_on(keep::set_implicit(&reach, &no, &keeping, "", change)),
        Err(Error::NotAuthorized)
    );
    assert!(keeping.load().unwrap().unwrap().paused());
}

#[test]
fn the_screen_lock_ends_paused_locks_and_unlocks_to_the_baseline() {
    let dirs = Dirs::new("screen");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let yes = FakeAuthority::new(true);
    pause_for(&reach, &keeping, 15).unwrap();
    block_on(keep::lock_for_screen(&reach, &yes, &keeping, "")).unwrap();
    let locked = baseline().with(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
    assert_eq!(reach.values(), locked);
    let hold = state(&reach, &keeping).hold.unwrap();
    assert!(hold.screen_lock);
    assert_eq!(hold.ended, Some(1_000), "Paused ended as the screen locked");
    assert_eq!(reach.timer(), None);
    block_on(keep::unlock_for_screen(&reach, &yes, &keeping, "")).unwrap();
    assert_eq!(reach.values(), baseline());
    let hold = state(&reach, &keeping).hold.unwrap();
    assert!(!hold.screen_lock);
    assert_eq!(hold.ended, Some(1_000));
    // a Locked the user chose has no hold and stays through an unlock
    block_on(keep::settle(&reach, &yes, &keeping, "")).unwrap();
    reach.set(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
    block_on(keep::lock_for_screen(&reach, &yes, &keeping, "")).unwrap();
    assert_eq!(dirs.hold_text(), None);
    block_on(keep::unlock_for_screen(&reach, &yes, &keeping, "")).unwrap();
    assert_eq!(reach.values(), locked);
}

#[test]
fn a_hold_directory_that_is_not_roots_alone_is_refused() {
    let dirs = Dirs::new("unsafe");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    fs::create_dir(dirs.run()).unwrap();
    fs::set_permissions(dirs.run(), fs::Permissions::from_mode(0o777)).unwrap();
    let read = block_on(keep::read_state(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        "",
    ));
    assert!(matches!(read, Err(Error::Refused(_))), "{read:?}");
    assert!(matches!(
        pause_for(&reach, &keeping, 15),
        Err(Error::Refused(_))
    ));
    assert_eq!(reach.values(), baseline());
    fs::remove_dir(dirs.run()).unwrap();
    let elsewhere = dirs.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, dirs.run()).unwrap();
    assert!(matches!(
        pause_for(&reach, &keeping, 15),
        Err(Error::Refused(_))
    ));
    assert!(fs::read_dir(&elsewhere).unwrap().next().is_none());
}

#[test]
fn a_hold_file_that_does_not_read_is_no_hold() {
    let dirs = Dirs::new("garbage");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    fs::write(dirs.run().join(HOLD_FILE), "not a hold [").unwrap();
    assert_eq!(state(&reach, &keeping).hold, None);
}

#[test]
fn the_active_preset_is_set_only_when_it_is_the_live_policy_and_cleared_with_its_preset() {
    let dirs = Dirs::new("active");
    let (reach, keeping, store) = (Timed::new(), dirs.keeping(), dirs.store());
    store
        .write(
            "home",
            "Home",
            &parse_rules(&format!("{KEYBOARD}\n")).unwrap(),
        )
        .unwrap();
    let yes = FakeAuthority::new(true);
    let set = |id: &str| {
        block_on(keep::set_active_preset(
            &reach,
            &store,
            &yes,
            &keeping,
            ("", id),
        ))
    };
    assert!(matches!(set("home"), Err(Error::Refused(_))));
    assert!(matches!(set("../x"), Err(Error::Refused(_))));
    assert!(matches!(set("missing"), Err(Error::Refused(_))));
    assert_eq!(state(&reach, &keeping).active_preset, None);
    block_on(reach.daemon.append_rule(
        &crate::rule::parse_rule(KEYBOARD).unwrap(),
        crate::daemon::Position::Last,
        false,
    ))
    .unwrap();
    set("home").unwrap();
    assert_eq!(
        state(&reach, &keeping).active_preset.as_deref(),
        Some("home")
    );
    assert!(keeping.take_changed());
    let file = fs::read_to_string(dirs.0.join("state").join(STATE_FILE)).unwrap();
    assert!(file.contains("active-preset = \"home\""), "{file}");
    keeping.deleted("work");
    assert_eq!(keeping.active_preset().unwrap().as_deref(), Some("home"));
    keeping.deleted("home");
    assert_eq!(keeping.active_preset().unwrap(), None);
    keeping.applied("work");
    assert_eq!(keeping.active_preset().unwrap().as_deref(), Some("work"));
}

#[test]
fn set_active_preset_asks_polkit_before_the_store_or_the_daemon() {
    let dirs = Dirs::new("active-never");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    let store = PresetStore::new(PathBuf::from("/nonexistent/usbguard-gui-keep-test"), 0);
    let no = FakeAuthority::refusing();
    let result = block_on(keep::set_active_preset(
        &reach,
        &store,
        &no,
        &keeping,
        ("", "home"),
    ));
    assert_eq!(result, Err(Error::NotAuthorized));
}

#[test]
fn the_state_goes_over_the_bus_and_each_change_is_announced() {
    use futures_util::StreamExt;
    use zbus::MessageStream;

    let dirs = Dirs::new("bus");
    let reach = Timed::new();
    let service =
        Service::new(reach.clone(), FakeAuthority::new(true), |_| {}).with_keeping(dirs.keeping());
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p()
        .serve_at(OBJECT_PATH, service);
    let client = connection::Builder::unix_stream(client_end).p2p();
    let (server, client) =
        block_on(async { futures_util::try_join!(server.build(), client.build()) }).unwrap();
    let mut messages = MessageStream::from(&client);
    let reply = block_on(client.call_method(
        None::<&str>,
        OBJECT_PATH,
        Some(INTERFACE),
        "Pause",
        &(15_u32,),
    ))
    .unwrap();
    assert_eq!(reply.body().deserialize::<u64>().unwrap(), 1_900);
    let announced = block_on(async {
        while let Some(Ok(message)) = messages.next().await {
            if message
                .header()
                .member()
                .is_some_and(|m| m.as_str() == STATE_CHANGED)
            {
                return true;
            }
        }
        false
    });
    assert!(announced);
    let reply =
        block_on(client.call_method(None::<&str>, OBJECT_PATH, Some(INTERFACE), "ReadState", &()))
            .unwrap();
    let map: std::collections::HashMap<String, zbus::OwnedVariant> =
        reply.body().deserialize().unwrap();
    let read = from_wire(&map);
    assert!(read.can_pause);
    assert_eq!(read.paused_until(), Some(1_900));
    drop(server);
}

#[test]
fn a_running_paused_whose_timer_cannot_be_put_back_ends() {
    let dirs = Dirs::new("no-timer");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    *reach.refuse_timer.lock().unwrap() = true;
    reach.at(1_100);
    assert!(pause_for(&reach, &keeping, 60).is_err());
    assert_eq!(reach.timer(), None);
    assert_eq!(
        reach.values(),
        baseline(),
        "no allow is left without a timer"
    );
    let hold = keeping.load().unwrap().unwrap();
    assert_eq!(hold.paused_until, None);
    assert_eq!(hold.ended, Some(1_100));
}

#[test]
fn a_new_paused_whose_timer_cannot_be_made_does_not_start() {
    let dirs = Dirs::new("no-first-timer");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    *reach.refuse_timer.lock().unwrap() = true;
    assert!(pause_for(&reach, &keeping, 15).is_err());
    assert_eq!(reach.values(), baseline());
    assert_eq!(dirs.hold_text(), None);
}

#[test]
fn a_dropped_paused_leaves_nothing_letting_unknown_devices_in() {
    let dirs = Dirs::new("drop-allow");
    let (reach, keeping) = (Timed::new(), dirs.keeping());
    pause_for(&reach, &keeping, 15).unwrap();
    // something else switched on Locked: the hold's values are gone, but allow is still set
    reach.set(Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block));
    assert_eq!(state(&reach, &keeping).hold, None);
    assert_eq!(reach.timer(), None);
    assert_eq!(reach.values().implicit, DeviceTarget::Block);
    assert_eq!(
        reach.values().inserted,
        InsertedDevicePolicy::Block,
        "only allow is undone"
    );
}

#[test]
fn logout_pause_is_restored_by_the_helper_without_a_frontend() {
    let dirs = Dirs::new("logout");
    let reach = Timed::new();
    let keeping = dirs.keeping();
    let authority = FakeAuthority::new(true);

    block_on(reach.daemon.append_rule(
        &crate::rule::parse_rule("block id 2222:0002").unwrap(),
        crate::daemon::Position::Last,
        false,
    ))
    .unwrap();
    assert_eq!(pause_for(&reach, &keeping, 0), Ok(0));
    assert_eq!(reach.timer(), Some((0, 2)));
    assert_eq!(reach.values(), paused());

    let blocked = reach
        .daemon
        .plug(PluggedDevice::new(0x2222, 0x0002, "Blocked stick"));
    let unknown = reach
        .daemon
        .plug(PluggedDevice::new(0x3333, 0x0003, "Unknown stick"));
    let devices = block_on(
        reach
            .daemon
            .list_devices(&crate::rule::Rule::new(crate::rule::Target::Match)),
    )
    .unwrap();
    assert!(
        devices
            .iter()
            .any(|device| device.handle == blocked && device.target == DeviceTarget::Block)
    );
    assert!(
        devices
            .iter()
            .any(|device| device.handle == unknown && device.target == DeviceTarget::Allow)
    );

    let hold = state(&reach, &keeping).hold.unwrap();
    assert!(hold.paused());
    assert_eq!(hold.paused_until, None);

    // A timer callback from a timed pause has no effect on the logout pause.
    block_on(keep::check_paused(
        &reach, &authority, &keeping, SENDER.0, false,
    ))
    .unwrap();
    block_on(keep::check_paused(
        &reach, &authority, &keeping, SENDER.0, true,
    ))
    .unwrap();
    assert_eq!(reach.values(), paused());

    *reach.session_alive.lock().unwrap() = false;
    // Read the hold from disk in a fresh helper.
    let restarted = dirs.keeping();
    block_on(keep::check_paused(
        &reach, &authority, &restarted, SENDER.0, true,
    ))
    .unwrap();
    assert_eq!(reach.values(), baseline());
    assert_eq!(reach.timer(), None);
    assert!(state(&reach, &restarted).hold.unwrap().ended.is_some());
}

#[test]
fn a_logout_pause_without_a_monitor_or_session_leaves_the_baseline_in_place() {
    let dirs = Dirs::new("logout-refused");
    let reach = Timed::new();
    let keeping = dirs.keeping();
    *reach.refuse_timer.lock().unwrap() = true;
    assert!(pause_for(&reach, &keeping, 0).is_err());
    assert_eq!(reach.values(), baseline());
    assert_eq!(state(&reach, &keeping).hold, None);
    *reach.refuse_timer.lock().unwrap() = false;
    *reach.session_alive.lock().unwrap() = false;
    assert!(pause_for(&reach, &keeping, 0).is_err());
    assert_eq!(reach.values(), baseline());
}

#[test]
fn a_queued_logout_check_does_not_end_a_new_timed_pause() {
    let dirs = Dirs::new("logout-to-timed");
    let reach = Timed::new();
    let keeping = dirs.keeping();
    assert_eq!(pause_for(&reach, &keeping, 0), Ok(0));
    assert_eq!(pause_for(&reach, &keeping, 5), Ok(1_300));

    *reach.session_alive.lock().unwrap() = false;
    block_on(keep::check_paused(
        &reach,
        &FakeAuthority::new(true),
        &keeping,
        SENDER.0,
        true,
    ))
    .unwrap();
    assert_eq!(reach.values(), paused());
    assert_eq!(reach.timer(), Some((1_300, 300)));
}
