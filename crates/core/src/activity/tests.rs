use std::fs;
use std::path::PathBuf;

use futures_executor::block_on;

use super::*;
use crate::daemon::{Daemon, FakeDaemon, PluggedDevice};
use crate::devices::{UsbIds, rows};
use crate::rule::{Rule, Target};

/// A directory of its own under the system's temporary directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "usbguard-gui-activity-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("nested").join(ACTIVITY_FILE)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn row_of(device: PluggedDevice) -> Row {
    let daemon = FakeDaemon::new();
    let _ = daemon.plug(device);
    let listed = block_on(daemon.list_devices(&Rule::new(Target::Match))).unwrap();
    rows(&listed, &UsbIds::default()).remove(0)
}

fn entry(n: u64) -> Entry {
    Entry {
        time: n,
        device: format!("Stick {n}"),
        port: "1-2".to_owned(),
        event: Event::PluggedBlocked,
    }
}

#[test]
fn an_entry_never_holds_the_serial() {
    let mut stick = PluggedDevice::new(0x0781, 0x5567, "Stick");
    stick.serial = "SERIAL-1234".to_owned();
    let entry = Entry::of(&row_of(stick), "1-1", Event::Allow, 7);
    assert_eq!(entry.device, "Stick");
    let dir = Dir::new("serial");
    let mut log = Log::open(Some(dir.file()));
    log.record(entry).unwrap();
    let text = fs::read_to_string(dir.file()).unwrap();
    assert!(!text.contains("SERIAL"), "{text}");
    assert!(!log.to_json().contains("SERIAL"));
}

#[test]
fn a_device_without_a_name_is_named_by_its_id() {
    let row = row_of(PluggedDevice::new(0x0781, 0x5567, ""));
    assert_eq!(Entry::of(&row, "", Event::Block, 1).device, "0781:5567");
}

#[test]
fn names_and_ports_are_plain_text() {
    let row = row_of(PluggedDevice::new(0x0781, 0x5567, "Evil\u{202e}\nName"));
    let entry = Entry::of(&row, "Left\u{202e}\nport", Event::PluggedAllowed, 1);
    assert_eq!(entry.device, "Evil Name");
    assert_eq!(entry.port, "Left port");
}

#[test]
fn events_follow_what_was_decided_and_what_was_done() {
    assert_eq!(Event::plugged(DeviceTarget::Reject), Event::PluggedRejected);
    assert_eq!(Event::plugged(DeviceTarget::Allow), Event::PluggedAllowed);
    assert_eq!(
        Event::done(Action::AllowAlways { only_port: true }),
        Event::AllowAlways
    );
    assert_eq!(Event::done(Action::Block), Event::Block);
}

#[test]
fn entries_survive_a_restart_and_the_file_carries_its_version() {
    let dir = Dir::new("persist");
    let mut log = Log::open(Some(dir.file()));
    log.record(entry(1)).unwrap();
    log.record(entry(2)).unwrap();
    let text = fs::read_to_string(dir.file()).unwrap();
    assert!(text.contains("version = 1"), "{text}");
    let again = Log::open(Some(dir.file()));
    assert_eq!(again.problem(), None);
    assert_eq!(again.entries(), [entry(1), entry(2)]);
}

#[test]
fn only_the_last_entries_are_kept() {
    let dir = Dir::new("limit");
    let mut log = Log::open(Some(dir.file()));
    for n in 0..(LIMIT as u64 + 3) {
        log.record(entry(n)).unwrap();
    }
    assert_eq!(log.entries().len(), LIMIT);
    assert_eq!(log.entries()[0].time, 3);
    assert_eq!(log.entries()[LIMIT - 1].time, LIMIT as u64 + 2);
    assert_eq!(Log::open(Some(dir.file())).entries().len(), LIMIT);
}

#[test]
fn clear_empties_the_log_and_the_file() {
    let dir = Dir::new("clear");
    let mut log = Log::open(Some(dir.file()));
    log.record(entry(1)).unwrap();
    log.clear().unwrap();
    assert_eq!(log.entries(), []);
    assert_eq!(Log::open(Some(dir.file())).entries(), []);
}

#[test]
fn the_page_gets_the_newest_entry_first() {
    let dir = Dir::new("json");
    let mut log = Log::open(Some(dir.file()));
    log.record(entry(1)).unwrap();
    log.record(entry(2)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&log.to_json()).unwrap();
    assert_eq!(json[0]["time"], 2);
    assert_eq!(json[1]["time"], 1);
    assert_eq!(json[0]["event"], "pluggedBlocked");
    assert_eq!(json[0]["device"], "Stick 2");
    assert_eq!(json[0]["port"], "1-2");
}

#[test]
fn an_unreadable_file_is_reported_and_left_untouched() {
    let dir = Dir::new("corrupt");
    fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
    fs::write(dir.file(), "this is [not toml").unwrap();
    let mut log = Log::open(Some(dir.file()));
    assert!(matches!(log.problem(), Some(Problem::Unreadable(_))));
    assert!(log.record(entry(1)).is_err());
    // this run still shows it
    assert_eq!(log.entries(), [entry(1)]);
    assert_eq!(fs::read_to_string(dir.file()).unwrap(), "this is [not toml");
}

#[test]
fn a_newer_file_is_reported_and_left_untouched() {
    let dir = Dir::new("newer");
    fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
    fs::write(dir.file(), "version = 9\nentries = []\n").unwrap();
    let mut log = Log::open(Some(dir.file()));
    assert_eq!(log.problem(), Some(&Problem::Newer(9)));
    assert!(log.clear().is_err());
    assert_eq!(
        fs::read_to_string(dir.file()).unwrap(),
        "version = 9\nentries = []\n"
    );
}

#[test]
fn without_a_home_directory_nothing_is_saved_but_the_run_still_sees_entries() {
    let mut log = Log::open(None);
    assert!(log.record(entry(1)).is_err());
    assert_eq!(log.entries().len(), 1);
}

#[test]
fn a_file_with_too_many_entries_is_trimmed_to_the_newest_when_opened() {
    let dir = Dir::new("trim");
    let all: Vec<Entry> = (0..LIMIT as u64 + 5).map(entry).collect();
    let text = toml::to_string(&Activity {
        entries: all,
        ..Activity::default()
    })
    .unwrap();
    fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
    fs::write(dir.file(), text).unwrap();
    let log = Log::open(Some(dir.file()));
    assert_eq!(log.entries().len(), LIMIT);
    assert_eq!(log.entries()[0].time, 5);
    assert_eq!(Log::open(Some(dir.file())).entries().len(), LIMIT);
}

#[test]
fn only_a_request_that_changed_the_device_is_an_entry() {
    use crate::daemon::Error;
    let always = Action::AllowAlways { only_port: false };
    assert_eq!(
        Event::for_outcome(Action::Allow, &Outcome::Done),
        Some(Event::Allow)
    );
    assert_eq!(
        Event::for_outcome(always, &Outcome::Shadowed),
        Some(Event::AllowAlways)
    );
    for outcome in [
        Outcome::Gone,
        Outcome::Busy,
        Outcome::Failed {
            error: Error::NotRunning,
            policy_changed: false,
        },
    ] {
        assert_eq!(Event::for_outcome(Action::Block, &outcome), None);
    }
}
