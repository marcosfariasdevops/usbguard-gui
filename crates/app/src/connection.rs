//! The daemon connection as a `QObject` that is also the list of connected devices (a
//! `QAbstractListModel`): `usbguard_gui_core::connection::run_with` on its own thread, its updates
//! queued onto the GUI thread. The pattern every bridge follows: the logic and the blocking waits live
//! in `core`, off the GUI thread; this file only converts and forwards, and nothing here ever waits
//! on D-Bus.
//!
//! The list is a model, not a list property, so the view keeps its scroll position, focus and
//! selection while devices come and go: `core` works out the inserts, removals and updates between
//! the old rows and the new ones ([`diff`]) and this file plays them into the model.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::collections::HashMap;
use std::path::Path;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use futures_channel::mpsc::{UnboundedSender, unbounded};
use usbguard_gui_core::activity::{Entry, Event};
use usbguard_gui_core::connection::{Command, State, Update, run_from};
use usbguard_gui_core::daemon::{DeviceHandle, SystemBus};
use usbguard_gui_core::desktop::{describe_row, device_entries, refused_while_busy, same_device};
use usbguard_gui_core::devices::{Action, Change, Outcome, Request, Row, UsbIds, diff, rows};
use usbguard_gui_core::keeper::{self, Keeper, LetIn, Notice};
use usbguard_gui_core::ports::{self, Layout, Layouts, Outline, PortId, Side};
use usbguard_gui_core::protection::{self, PAUSE_DEFAULT, Protection, Wanted};
use usbguard_gui_core::store::{File, State as Stored, ports_path, state_path};

use crate::{active, activity, rules};

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 14] = [
    "handle",
    "deviceName",
    "vendor",
    "product",
    "deviceId",
    "kind",
    "kindIcon",
    "alsoKinds",
    "port",
    "deviceState",
    "scope",
    "input",
    "label",
    "unreadable",
];

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// Whether USBGuard can be reached, and the devices it lists. `state` is one of `connecting`,
        /// `connected`, `notRunning`, `notInstalled`, `incompatible`, `readsDenied` and `error`; `detail`
        /// is the system's text for `incompatible` and `error`; `policyEmpty` is true while the daemon holds
        /// no rules; `busy` is true while a device action waits for its password prompt. `protection` is
        /// `protected`, `locked`, `paused` or `custom` while connected and empty otherwise; `helper` says
        /// whether the helper that turns protection back on without a prompt is installed (ADR 0007);
        /// `baselineGuarded` is false when the baseline allows unknown devices: Protected cannot be reached then;
        /// `pausedUntil` is when Paused ends on its own, in seconds since the epoch, or 0 (#13);
        /// `blockLetInAt` is when the devices Paused let in are blocked, or 0 (#61);
        /// `screenRetryAt` is when a switch for the screen lock that failed is asked again, or 0 (#68);
        /// `deviceMenu` is the devices as a JSON array of `{handle, label, state}`, for the tray menu.
        /// `stateProblem` is empty, or `unreadable`, `newer` or `unwritable` when the state file
        /// cannot keep Paused (`stateProblemDetail` says why, `statePath` where); Paused is not
        /// offered then (ADR 0009, ADR 0010). `portMap` is the computer's USB ports with what is in
        /// them, as JSON (`usbguard_gui_core::ports::Outline::to_json`), read again whenever the
        /// devices change (ADR 0013) and when `refreshPorts` asks, with the user's corrections from
        /// `ports.toml` (ADR 0016); `portsProblem` says why a correction could not be saved, or is empty;
        /// `portLayouts` is the layouts as JSON `{active, names}` (`Layouts::to_json`).
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, state)]
        #[qproperty(QString, detail)]
        #[qproperty(i32, device_count)]
        #[qproperty(bool, policy_empty)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, protection)]
        #[qproperty(bool, helper)]
        #[qproperty(bool, baseline_guarded)]
        #[qproperty(i64, paused_until)]
        #[qproperty(i64, block_let_in_at)]
        #[qproperty(i64, screen_retry_at)]
        #[qproperty(QString, device_menu)]
        #[qproperty(QString, state_problem)]
        #[qproperty(QString, state_problem_detail)]
        #[qproperty(QString, state_path)]
        #[qproperty(QString, port_map)]
        #[qproperty(QString, ports_problem)]
        #[qproperty(QString, port_layouts)]
        type DaemonConnection = super::DaemonConnectionRust;

        #[cxx_override]
        fn data(self: &DaemonConnection, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        fn row_count(self: &DaemonConnection, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn role_names(self: &DaemonConnection) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(
            self: &DaemonConnection,
            row: i32,
            column: i32,
            parent: &QModelIndex,
        ) -> QModelIndex;

        #[inherit]
        unsafe fn begin_insert_rows(
            self: Pin<&mut DaemonConnection>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        unsafe fn end_insert_rows(self: Pin<&mut DaemonConnection>);

        #[inherit]
        unsafe fn begin_remove_rows(
            self: Pin<&mut DaemonConnection>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        unsafe fn end_remove_rows(self: Pin<&mut DaemonConnection>);

        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut DaemonConnection>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// A device action ended. `result` is `done`, `denied`, `notRunning`, `error`, `gone`, `busy`,
        /// `shadowed`, or `confirmCertain` and `confirmPossible` when blocking would lock the user out
        /// (nothing was changed; `names` are the input devices that would stop working, one per line).
        /// `policyChanged`: an Allow always wrote its rule before it failed.
        #[qsignal]
        fn action_finished(
            self: Pin<&mut DaemonConnection>,
            handle: i32,
            result: &QString,
            detail: &QString,
            names: &QString,
            policy_changed: bool,
        );

        /// A change of state ended. `wanted` is `protected`, `locked` or `paused`; `result` is
        /// `done`, `denied`, `notRunning`, `noHelper` (unattended, and a change needed a prompt),
        /// `busy`, `error`, `noState` (Paused was refused before any prompt: the state file cannot
        /// keep it, see `stateProblem`), or `confirm` when Locked would block every input device as it is next
        /// plugged in (nothing was changed; `names` one per line).
        #[qsignal]
        fn protect_finished(
            self: Pin<&mut DaemonConnection>,
            wanted: &QString,
            result: &QString,
            detail: &QString,
            names: &QString,
        );

        /// A device was plugged in and blocked; it is in the list by now (see `describe`).
        /// `secondKeyboard`: it is a keyboard and another keyboard is connected.
        #[qsignal]
        fn device_blocked(self: Pin<&mut DaemonConnection>, handle: i32, second_keyboard: bool);

        /// Paused has ended, by its deadline, by hand or elsewhere. `late`: it was found at start, past
        /// its deadline, so nobody was there when it should have ended. `devices` is a JSON array of
        /// the devices let in meanwhile that this run saw. `blockAt`: when the ones the policy would
        /// not let in are blocked, in seconds since the epoch, or 0 when they are not.
        #[qsignal]
        fn paused_ended(
            self: Pin<&mut DaemonConnection>,
            late: bool,
            devices: &QString,
            block_at: i64,
        );

        /// The grace period after Paused is over: `devices` is a JSON array of `{handle, result,
        /// detail}`, `result` one of `blocked`, `settled` (gone, blocked already, or allowed by a rule
        /// now), `lastInput` (kept: it is the last keyboard or mouse) and `failed`.
        #[qsignal]
        fn let_in_blocked(self: Pin<&mut DaemonConnection>, devices: &QString);

        /// The answer to `checkLockOut`: the input devices Locked would block as they are next
        /// plugged in, one per line, or empty when another keyboard or mouse would keep working.
        #[qsignal]
        fn lock_out_checked(self: Pin<&mut DaemonConnection>, names: &QString);

        /// The screen unlocked and the Locked it brought is over. `devices`: a JSON array of the
        /// handles of the devices plugged in and blocked meanwhile.
        #[qsignal]
        fn unlocked(self: Pin<&mut DaemonConnection>, devices: &QString);

        /// A device was plugged in while Paused and no rule matched it, so it was allowed.
        #[qsignal]
        fn device_let_in(self: Pin<&mut DaemonConnection>, handle: i32);

        /// A device in the list as JSON `{label, vendor, port, kind, scope, state}`, with its strings
        /// cleaned as the list shows them; `{}` when it is not connected.
        #[qinvokable]
        fn describe(self: &DaemonConnection, handle: i32) -> QString;

        /// Whether the device with this handle still has this label and port, as a notification
        /// described it: a handle is used again for another device.
        #[qinvokable]
        fn same_device(
            self: &DaemonConnection,
            handle: i32,
            label: &QString,
            port: &QString,
        ) -> bool;

        /// Try to connect now.
        #[qinvokable]
        fn retry(self: &DaemonConnection);

        /// Reads the ports again, for a page that opens with no daemon event to go by.
        #[qinvokable]
        fn refresh_ports(self: Pin<&mut DaemonConnection>);

        /// Names the port `id`; an empty name removes it.
        #[qinvokable]
        fn rename_port(self: Pin<&mut DaemonConnection>, id: &QString, name: &QString);

        /// Puts the port `id` on a side (`left`, `right`, `back`, `front`), or "" for the firmware's.
        #[qinvokable]
        fn place_port(self: Pin<&mut DaemonConnection>, id: &QString, side: &QString);

        #[qinvokable]
        fn hide_port(self: Pin<&mut DaemonConnection>, id: &QString, hidden: bool);

        /// Moves the port `id` `step` places along its side, negative towards the start.
        #[qinvokable]
        fn move_port(self: Pin<&mut DaemonConnection>, id: &QString, step: i32);

        /// Back to what the firmware says for the port `id`, or for every port when `id` is empty.
        #[qinvokable]
        fn reset_ports(self: Pin<&mut DaemonConnection>, id: &QString);

        /// Adds a layout named `name` and makes it active, a copy of the active one when `copy`.
        #[qinvokable]
        fn add_layout(self: Pin<&mut DaemonConnection>, name: &QString, copy: bool);

        #[qinvokable]
        fn rename_layout(self: Pin<&mut DaemonConnection>, index: i32, name: &QString);

        #[qinvokable]
        fn remove_layout(self: Pin<&mut DaemonConnection>, index: i32);

        #[qinvokable]
        fn switch_layout(self: Pin<&mut DaemonConnection>, index: i32);

        /// Move to a protection state: `protected`, `locked` or `paused`. `confirmed`: the user has seen
        /// the lock-out warning. `unattended`: nobody can answer a password prompt.
        #[qinvokable]
        fn protect(
            self: Pin<&mut DaemonConnection>,
            wanted: &QString,
            confirmed: bool,
            unattended: bool,
        );

        /// Paused for `minutes` (5, 15 or 60; anything else is 15). It ends on its own.
        #[qinvokable]
        fn pause(self: Pin<&mut DaemonConnection>, minutes: i32);

        /// Looks at the clock: ends Paused when its deadline has come. Called by a timer while Paused.
        #[qinvokable]
        fn tick(self: Pin<&mut DaemonConnection>);

        /// Whether the screen is locked now and whether Locked while it is locked is on (#16).
        /// Called at start and whenever either changes.
        #[qinvokable]
        fn screen(self: Pin<&mut DaemonConnection>, locked: bool, enabled: bool);

        /// Runs the lock-out guard for Locked without changing anything. Answered by
        /// `lockOutChecked`.
        #[qinvokable]
        fn check_lock_out(self: Pin<&mut DaemonConnection>);

        /// Ends Paused now without a password prompt, as when the app is quitting. Answered by
        /// `protectFinished` for `protected`.
        #[qinvokable]
        fn end_paused(self: Pin<&mut DaemonConnection>);

        /// Last chance as the app quits: ends a Paused still on, waiting for the helper a few seconds.
        #[qinvokable]
        fn end_paused_on_exit(self: &DaemonConnection);

        /// Allow the device now; no rule is written.
        #[qinvokable]
        fn allow(self: Pin<&mut DaemonConnection>, handle: i32);

        /// Block the device and write a block rule. `confirmed`: the user has seen the lock-out warning.
        #[qinvokable]
        fn block(self: Pin<&mut DaemonConnection>, handle: i32, confirmed: bool);

        /// Add a rule that allows the device, then allow it now.
        #[qinvokable]
        fn allow_always(self: Pin<&mut DaemonConnection>, handle: i32, only_port: bool);
    }

    impl cxx_qt::Threading for DaemonConnection {}
    impl cxx_qt::Initialize for DaemonConnection {}
}

// why: each bool is a QML property the bridge declares, one field apiece
#[allow(clippy::struct_excessive_bools)]
pub struct DaemonConnectionRust {
    state: QString,
    detail: QString,
    device_count: i32,
    policy_empty: bool,
    busy: bool,
    protection: QString,
    helper: bool,
    baseline_guarded: bool,
    paused_until: i64,
    block_let_in_at: i64,
    screen_retry_at: i64,
    device_menu: QString,
    state_problem: QString,
    state_problem_detail: QString,
    state_path: QString,
    port_map: QString,
    ports_problem: QString,
    port_layouts: QString,
    ports_file: File<Layouts>,
    outline: Outline,
    rows: Vec<Row>,
    next_ticket: u64,
    /// The device each device request in flight is about, as the list had it when the user asked:
    /// the activity names it even when it has left the list by the time the request ends.
    asked: HashMap<u64, Row>,
    /// The ticket of the lock-out check in flight, if one is.
    lock_check: Option<u64>,
    commands: Option<UnboundedSender<Command>>,
    keeper: Option<Keeper>,
}

impl Default for DaemonConnectionRust {
    fn default() -> Self {
        Self {
            state: QString::from(State::Connecting.key()),
            detail: QString::default(),
            device_count: 0,
            policy_empty: false,
            busy: false,
            protection: QString::default(),
            helper: false,
            baseline_guarded: true,
            paused_until: 0,
            block_let_in_at: 0,
            screen_retry_at: 0,
            device_menu: QString::from("[]"),
            state_problem: QString::default(),
            state_problem_detail: QString::default(),
            state_path: QString::default(),
            port_map: QString::from(Outline::default().to_json().as_str()),
            ports_problem: QString::default(),
            port_layouts: QString::from(Layouts::default().to_json().as_str()),
            ports_file: File::open(ports_path()),
            outline: Outline::default(),
            rows: Vec::new(),
            next_ticket: 0,
            asked: HashMap::new(),
            lock_check: None,
            commands: None,
            keeper: None,
        }
    }
}

/// Seconds since the Unix epoch.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The ports in `/sys` with `rows` in them and `layout`'s corrections; no ports when sysfs cannot
/// be read.
fn outline_of(rows: &[Row], layout: Option<&Layout>) -> Outline {
    let map = ports::scan(Path::new("/sys")).unwrap_or_else(|error| {
        log::warn!("cannot read the USB ports from /sys: {error}");
        ports::Map::default()
    });
    Outline::new(&map, rows, layout)
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

impl ffi::DaemonConnection {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = usize::try_from(index.row())
            .ok()
            .and_then(|at| self.rust().rows.get(at))
        else {
            return QVariant::default();
        };
        match role - USER_ROLE {
            0 => QVariant::from(&i32::try_from(row.handle.0).unwrap_or(i32::MAX)),
            1 => text(&row.name),
            2 => text(&row.vendor),
            3 => text(&row.product),
            4 => text(&row.id),
            5 => text(row.kinds[0].key()),
            6 => text(row.kinds[0].icon()),
            7 => text(
                &row.kinds[1..]
                    .iter()
                    .map(|kind| kind.key())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            8 => text(&row.port),
            9 => text(row.state_key()),
            10 => text(row.scope_key()),
            11 => QVariant::from(&row.input),
            12 => text(row.label()),
            13 => QVariant::from(&row.unreadable),
            _ => QVariant::default(),
        }
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        i32::try_from(self.rust().rows.len()).unwrap_or(i32::MAX)
    }

    // why: a Qt override has to take self, the roles are the same for every model
    #[allow(clippy::unused_self)]
    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (at, name) in (USER_ROLE..).zip(ROLES) {
            names.insert(at, QByteArray::from(name));
        }
        names
    }

    fn retry(&self) {
        self.send_command(Command::Retry);
    }

    fn refresh_ports(mut self: Pin<&mut Self>) {
        let outline = outline_of(&self.rust().rows, self.rust().ports_file.value().current());
        let json = QString::from(outline.to_json().as_str());
        let layouts = QString::from(self.rust().ports_file.value().to_json().as_str());
        self.as_mut().rust_mut().outline = outline;
        self.as_mut().set_port_layouts(layouts);
        self.as_mut().set_port_map(json);
    }

    /// Changes the corrections, saves them and draws the ports again.
    fn correct_ports(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Layouts, &Outline)) {
        let outline = self.rust().outline.clone();
        let saved = self
            .as_mut()
            .rust_mut()
            .ports_file
            .update(|layouts| change(layouts, &outline));
        let problem = saved.err().map_or_else(String::new, |problem| {
            log::warn!("port corrections not saved: {}", problem.detail());
            problem.detail()
        });
        self.as_mut()
            .set_ports_problem(QString::from(problem.as_str()));
        self.refresh_ports();
    }

    fn rename_port(self: Pin<&mut Self>, id: &QString, name: &QString) {
        let (id, name) = (PortId::from_string(id.to_string()), name.to_string());
        self.correct_ports(|layouts, _| layouts.current_mut().correct(&id, |c| c.name = name));
    }

    fn place_port(self: Pin<&mut Self>, id: &QString, side: &QString) {
        let (id, side) = (
            PortId::from_string(id.to_string()),
            Side::from_key(&side.to_string()),
        );
        // a port moved to another side starts at that side's end
        self.correct_ports(|layouts, _| {
            layouts.current_mut().correct(&id, |c| {
                c.side = side;
                c.order = None;
            });
        });
    }

    fn hide_port(self: Pin<&mut Self>, id: &QString, hidden: bool) {
        let id = PortId::from_string(id.to_string());
        self.correct_ports(|layouts, _| layouts.current_mut().correct(&id, |c| c.hidden = hidden));
    }

    fn move_port(self: Pin<&mut Self>, id: &QString, step: i32) {
        let id = PortId::from_string(id.to_string());
        self.correct_ports(|layouts, outline| {
            layouts.move_along(outline, &id, step);
        });
    }

    fn add_layout(self: Pin<&mut Self>, name: &QString, copy: bool) {
        let name = name.to_string();
        self.correct_ports(|layouts, _| {
            layouts.add(&name, copy);
        });
    }

    fn rename_layout(self: Pin<&mut Self>, index: i32, name: &QString) {
        let name = name.to_string();
        if let Ok(index) = usize::try_from(index) {
            self.correct_ports(|layouts, _| {
                layouts.rename(index, &name);
            });
        }
    }

    fn remove_layout(self: Pin<&mut Self>, index: i32) {
        if let Ok(index) = usize::try_from(index) {
            self.correct_ports(|layouts, _| {
                layouts.remove(index);
            });
        }
    }

    fn switch_layout(self: Pin<&mut Self>, index: i32) {
        if let Ok(index) = usize::try_from(index) {
            self.correct_ports(|layouts, _| {
                layouts.switch(index);
            });
        }
    }

    fn reset_ports(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        self.correct_ports(|layouts, _| {
            if id.is_empty() {
                layouts.reset_all();
            } else {
                layouts.reset(&PortId::from_string(id));
            }
        });
    }

    fn allow(self: Pin<&mut Self>, handle: i32) {
        self.act(handle, Action::Allow, false);
    }

    fn block(self: Pin<&mut Self>, handle: i32, confirmed: bool) {
        self.act(handle, Action::Block, confirmed);
    }

    fn allow_always(self: Pin<&mut Self>, handle: i32, only_port: bool) {
        self.act(handle, Action::AllowAlways { only_port }, false);
    }

    fn protect(mut self: Pin<&mut Self>, wanted: &QString, confirmed: bool, unattended: bool) {
        let wanted = match wanted.to_string().as_str() {
            "protected" => Wanted::Protected,
            "locked" => Wanted::Locked,
            "paused" => {
                self.pause(i32::try_from(PAUSE_DEFAULT).unwrap_or(15));
                return;
            }
            other => {
                log::warn!("unknown protection state asked for: {other}");
                return;
            }
        };
        let ticket = self.rust().next_ticket + 1;
        self.as_mut().rust_mut().next_ticket = ticket;
        let request = protection::Request {
            ticket,
            wanted,
            confirmed,
            unattended,
            check_only: false,
        };
        self.send_command(Command::Protect(request));
    }

    fn pause(mut self: Pin<&mut Self>, minutes: i32) {
        let ticket = self.rust().next_ticket + 1;
        self.as_mut().rust_mut().next_ticket = ticket;
        let minutes = u64::try_from(minutes).unwrap_or(PAUSE_DEFAULT);
        let asked = self
            .as_mut()
            .rust_mut()
            .keeper
            .as_mut()
            .map(|keeper| keeper.pause(ticket, minutes));
        match asked {
            Some(Ok(command)) => {
                self.send_command(command);
            }
            Some(Err(problem)) => {
                log::warn!(
                    "Paused refused: state file: {}: {}",
                    problem.key(),
                    problem.detail()
                );
                self.as_mut().show_state_problem();
                self.protect_finished(
                    &QString::from("paused"),
                    &QString::from("noState"),
                    &QString::from(problem.detail().as_str()),
                    &QString::default(),
                );
            }
            None => {}
        }
    }

    /// Shows why the state file cannot keep Paused, if it cannot.
    fn show_state_problem(mut self: Pin<&mut Self>) {
        let (key, detail, path) = self.rust().keeper.as_ref().map_or_default(|keeper| {
            let path = keeper.path().map_or_default(|p| p.display().to_string());
            keeper.problem().map_or_else(
                || (String::new(), String::new(), path.clone()),
                |p| (p.key().to_owned(), p.detail(), path.clone()),
            )
        });
        self.as_mut().set_state_problem(QString::from(key.as_str()));
        self.as_mut()
            .set_state_problem_detail(QString::from(detail.as_str()));
        self.set_state_path(QString::from(path.as_str()));
    }

    fn tick(mut self: Pin<&mut Self>) {
        let now = unix_now();
        let notices = self
            .as_mut()
            .rust_mut()
            .keeper
            .as_mut()
            .map(|keeper| keeper.tick(now));
        self.kept(notices.unwrap_or_default());
    }

    fn screen(mut self: Pin<&mut Self>, locked: bool, enabled: bool) {
        let now = unix_now();
        let notices = self
            .as_mut()
            .rust_mut()
            .keeper
            .as_mut()
            .map(|keeper| keeper.screen(locked, enabled, now));
        self.kept(notices.unwrap_or_default());
    }

    fn check_lock_out(mut self: Pin<&mut Self>) {
        let ticket = self.rust().next_ticket + 1;
        let mut rust = self.as_mut().rust_mut();
        rust.next_ticket = ticket;
        rust.lock_check = Some(ticket);
        self.send_command(Command::Protect(protection::Request {
            ticket,
            wanted: Wanted::Locked,
            confirmed: false,
            unattended: true,
            check_only: true,
        }));
    }

    fn end_paused(mut self: Pin<&mut Self>) {
        let now = unix_now();
        if let Some(keeper) = self.as_mut().rust_mut().keeper.as_mut() {
            keeper.end_now(now);
        }
    }

    fn end_paused_on_exit(&self) {
        let Some(keeper) = self.rust().keeper.as_ref() else {
            return;
        };
        let Some(hold) = keeper.hold().filter(|_| keeper.paused()) else {
            return;
        };
        match keeper::end_on_exit(hold) {
            Ok(()) => log::info!("Paused ended as the app quit"),
            Err(error) => log::warn!("Paused could not be ended as the app quit: {error}"),
        }
    }

    /// Feeds an update to the keeper and shows what it says. Runs on the GUI thread.
    fn keep(mut self: Pin<&mut Self>, update: &Update) {
        let now = unix_now();
        let notices = self
            .as_mut()
            .rust_mut()
            .keeper
            .as_mut()
            .map(|keeper| keeper.hear(update, now));
        self.kept(notices.unwrap_or_default());
    }

    fn kept(mut self: Pin<&mut Self>, notices: Vec<Notice>) {
        // a hold that was just kept, or not, may have changed what the state file can do
        self.as_mut().show_state_problem();
        let deadline = self
            .rust()
            .keeper
            .as_ref()
            .and_then(Keeper::deadline)
            .and_then(|until| i64::try_from(until).ok())
            .unwrap_or(0);
        self.as_mut().set_paused_until(deadline);
        let block_at = self
            .rust()
            .keeper
            .as_ref()
            .and_then(Keeper::block_at)
            .and_then(|at| i64::try_from(at).ok())
            .unwrap_or(0);
        self.as_mut().set_block_let_in_at(block_at);
        let retry_at = self
            .rust()
            .keeper
            .as_ref()
            .and_then(Keeper::retry_at)
            .and_then(|at| i64::try_from(at).ok())
            .unwrap_or(0);
        self.as_mut().set_screen_retry_at(retry_at);
        for notice in notices {
            match notice {
                Notice::Deadline(_) => {}
                Notice::LetIn(handle) => {
                    log::info!("device {handle} was let in while Paused");
                    self.as_mut()
                        .device_let_in(i32::try_from(handle.0).unwrap_or(i32::MAX));
                }
                Notice::PausedEnded {
                    late,
                    let_in,
                    block_at,
                } => {
                    log::info!("Paused ended{}", if late { " (found late)" } else { "" });
                    let ids = let_in
                        .iter()
                        .map(|handle| handle.0.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    self.as_mut().paused_ended(
                        late,
                        &QString::from(format!("[{ids}]").as_str()),
                        block_at.and_then(|at| i64::try_from(at).ok()).unwrap_or(0),
                    );
                }
                Notice::LetInBlocked(results) => {
                    let devices: Vec<serde_json::Value> = results
                        .iter()
                        .map(|(handle, result)| {
                            let (key, detail) = match result {
                                LetIn::Blocked => ("blocked", String::new()),
                                LetIn::Settled => ("settled", String::new()),
                                LetIn::LastInput => ("lastInput", String::new()),
                                LetIn::Failed(error) => ("failed", error.to_string()),
                            };
                            log::info!("device {handle} let in while Paused: {key} {detail}");
                            serde_json::json!({"handle": handle.0, "result": key, "detail": detail})
                        })
                        .collect();
                    self.as_mut().let_in_blocked(&QString::from(
                        serde_json::Value::Array(devices).to_string().as_str(),
                    ));
                }
                Notice::EndFailed(outcome) => {
                    log::warn!("Paused could not be ended: {}", outcome.key());
                }
                Notice::Unlocked { blocked } => {
                    log::info!("the screen unlocked; Locked is over");
                    let ids = blocked
                        .iter()
                        .map(|handle| handle.0.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    self.as_mut()
                        .unlocked(&QString::from(format!("[{ids}]").as_str()));
                }
                Notice::ScreenFailed { locking, outcome } => {
                    log::warn!(
                        "Locked could not be {} as the screen {}: {}",
                        if locking { "switched on" } else { "left" },
                        if locking { "locked" } else { "unlocked" },
                        outcome.key()
                    );
                }
            }
        }
    }

    fn send_command(&self, command: Command) -> bool {
        // why: a send fails only when the thread has ended, and then there is nothing to ask
        self.rust()
            .commands
            .as_ref()
            .is_some_and(|commands| commands.unbounded_send(command).is_ok())
    }

    fn act(mut self: Pin<&mut Self>, handle: i32, action: Action, confirmed: bool) {
        let Ok(handle) = u32::try_from(handle) else {
            return;
        };
        if let Some(result) = refused_while_busy(*self.busy()) {
            // one change at a time: say so, so that whoever asked is not left waiting
            self.action_finished(
                i32::try_from(handle).unwrap_or(i32::MAX),
                &QString::from(result),
                &QString::default(),
                &QString::default(),
                false,
            );
            return;
        }
        let ticket = self.rust().next_ticket + 1;
        self.as_mut().rust_mut().next_ticket = ticket;
        let request = Request {
            ticket,
            device: DeviceHandle(handle),
            action,
            confirmed,
        };
        if matches!(action, Action::AllowAlways { .. }) {
            active::allow_always_started();
        }
        let row = self
            .rust()
            .rows
            .iter()
            .find(|row| row.handle.0 == handle)
            .cloned();
        if self.send_command(Command::Act(request)) {
            if let Some(row) = row {
                self.as_mut().rust_mut().asked.insert(ticket, row);
            }
            self.set_busy(true);
        }
    }

    /// Runs on the GUI thread, queued by the connection thread.
    fn apply(mut self: Pin<&mut Self>, state: &State, new: &[Row]) {
        // Counts and kinds only: a device serial is never logged.
        match state {
            State::Connected { devices } => {
                log::info!("connected to USBGuard, {} devices", devices.len());
            }
            State::Error(why) | State::Incompatible(why) => log::warn!("{}: {why}", state.key()),
            _ => log::info!("{}", state.key()),
        }
        self.as_mut().set_state(QString::from(state.key()));
        self.as_mut().set_detail(QString::from(state.detail()));
        if !matches!(state, State::Connected { .. }) {
            self.as_mut().set_protection(QString::default());
        }
        self.replace(new);
    }

    fn protection_read(
        mut self: Pin<&mut Self>,
        protection: Protection,
        guarded: bool,
        helper: bool,
    ) {
        log::info!("protection: {}", protection.key());
        self.as_mut()
            .set_protection(QString::from(protection.key()));
        self.as_mut().set_baseline_guarded(guarded);
        self.set_helper(helper);
    }

    fn protected(
        mut self: Pin<&mut Self>,
        request: &protection::Request,
        outcome: &protection::Outcome,
    ) {
        if request.check_only {
            if self.rust().lock_check == Some(request.ticket) {
                self.as_mut().rust_mut().lock_check = None;
                let names = match outcome {
                    protection::Outcome::NeedsConfirmation { names, .. } => names.join("\n"),
                    _ => String::new(),
                };
                self.lock_out_checked(&QString::from(names.as_str()));
            }
            return;
        }
        log::info!("protection {:?}: {}", request.wanted, outcome.key());
        let wanted = match request.wanted {
            Wanted::Protected => "protected",
            Wanted::Locked => "locked",
            Wanted::Paused => "paused",
        };
        let (detail, names) = match outcome {
            protection::Outcome::Failed(error) => (error.to_string(), String::new()),
            protection::Outcome::NeedsConfirmation { names, .. } => {
                (String::new(), names.join("\n"))
            }
            _ => (String::new(), String::new()),
        };
        self.protect_finished(
            &QString::from(wanted),
            &QString::from(outcome.key()),
            &QString::from(detail.as_str()),
            &QString::from(names.as_str()),
        );
    }

    /// Adds an entry for `row` to the recent activity (#27), with the port as the user named it.
    fn note(&self, row: &Row, event: Event) {
        let port = self
            .rust()
            .outline
            .port_name(&row.port)
            .unwrap_or_else(|| row.port.clone());
        activity::record(Entry::of(row, &port, event, unix_now()));
    }

    /// A device was plugged in and the daemon decided it. Runs after the list and the ports have
    /// been brought up to date, so the port has its name.
    fn plugged(self: Pin<&mut Self>, row: &Row) {
        self.note(row, Event::plugged(row.state));
    }

    fn blocked(self: Pin<&mut Self>, handle: DeviceHandle, second_keyboard: bool) {
        log::info!("device {handle} was plugged in and blocked");
        self.device_blocked(i32::try_from(handle.0).unwrap_or(i32::MAX), second_keyboard);
    }

    fn same_device(&self, handle: i32, label: &QString, port: &QString) -> bool {
        same_device(
            &self.describe(handle).to_string(),
            &label.to_string(),
            &port.to_string(),
        )
    }

    fn describe(&self, handle: i32) -> QString {
        let row = u32::try_from(handle)
            .ok()
            .and_then(|handle| self.rust().rows.iter().find(|row| row.handle.0 == handle));
        QString::from(row.map_or_else(|| "{}".to_owned(), describe_row).as_str())
    }

    /// Plays the changes from the rows now to `new` into the model, so a view keeps its place.
    fn replace(mut self: Pin<&mut Self>, new: &[Row]) {
        let no_parent = QModelIndex::default();
        for change in diff(&self.rust().rows, new) {
            match change {
                Change::Remove(at) => {
                    let row = i32::try_from(at).unwrap_or(i32::MAX);
                    // why: the begin and end calls bracket the one edit of the rows between them, as Qt requires
                    unsafe { self.as_mut().begin_remove_rows(&no_parent, row, row) };
                    self.as_mut().rust_mut().rows.remove(at);
                    unsafe { self.as_mut().end_remove_rows() };
                }
                Change::Insert(at) => {
                    let row = i32::try_from(at).unwrap_or(i32::MAX);
                    // why: as above
                    unsafe { self.as_mut().begin_insert_rows(&no_parent, row, row) };
                    self.as_mut().rust_mut().rows.insert(at, new[at].clone());
                    unsafe { self.as_mut().end_insert_rows() };
                }
                Change::Update(at) => {
                    self.as_mut().rust_mut().rows[at] = new[at].clone();
                    let index = self.index(i32::try_from(at).unwrap_or(i32::MAX), 0, &no_parent);
                    self.as_mut()
                        .data_changed(&index, &index, &QList::<i32>::default());
                }
            }
        }
        let count = i32::try_from(self.rust().rows.len()).unwrap_or(i32::MAX);
        let menu = device_entries(&self.rust().rows);
        self.as_mut().set_device_menu(QString::from(menu.as_str()));
        self.as_mut().set_device_count(count);
        // a device that came or went may be a hub or a dock, with ports of its own (ADR 0013)
        self.refresh_ports();
    }

    fn finish(mut self: Pin<&mut Self>, request: &Request, outcome: &Outcome) {
        log::info!("device action {:?}: {}", request.action, outcome.key());
        let asked = self.as_mut().rust_mut().asked.remove(&request.ticket);
        if let Some(row) = asked
            && let Some(event) = Event::for_outcome(request.action, outcome)
        {
            self.note(&row, event);
        }
        self.as_mut().set_busy(false);
        let names = match outcome {
            Outcome::NeedsConfirmation { names, .. } => names.join("\n"),
            _ => String::new(),
        };
        let policy_changed = matches!(
            outcome,
            Outcome::Failed {
                policy_changed: true,
                ..
            }
        );
        self.action_finished(
            i32::try_from(request.device.0).unwrap_or(i32::MAX),
            &QString::from(outcome.key()),
            &QString::from(outcome.detail().as_str()),
            &QString::from(names.as_str()),
            policy_changed,
        );
    }
}

impl cxx_qt::Initialize for ffi::DaemonConnection {
    fn initialize(mut self: Pin<&mut Self>) {
        let (commands, receiver) = unbounded();
        rules::connect(commands.clone());
        let keeper = Keeper::new(File::<Stored>::open(state_path()), commands.clone());
        if let Some(problem) = keeper.problem() {
            log::warn!("state file: {}: {}", problem.key(), problem.detail());
        }
        let hold = keeper.hold().cloned();
        self.as_mut().rust_mut().keeper = Some(keeper);
        self.as_mut().show_state_problem();
        self.as_mut().rust_mut().commands = Some(commands);
        let gui = self.qt_thread();
        let spawned = thread::Builder::new()
            .name("usbguard-connection".to_owned())
            .spawn(move || {
                // read here, off the GUI thread; a missing file only means fewer names
                let ids = UsbIds::load();
                let bus = SystemBus::new();
                futures_executor::block_on(run_from(&bus, receiver, hold, |update| {
                    if matches!(
                        update,
                        Update::State(_)
                            | Update::Protection { .. }
                            | Update::Protected { .. }
                            | Update::LetIn { .. }
                            | Update::LetInBlocked(_)
                            | Update::Blocked { .. }
                    ) {
                        let heard = update.clone();
                        // why: a failed queue means the object is gone, and nobody is left to tell
                        gui.queue(move |object| object.keep(&heard)).ok();
                    }
                    // why: as above
                    match update {
                        Update::State(state) => {
                            let new = if let State::Connected { devices } = &state {
                                rows(devices, &ids)
                            } else {
                                rules::cleared();
                                active::listed(&Err(usbguard_gui_core::daemon::Error::NotRunning));
                                Vec::new()
                            };
                            gui.queue(move |object| object.apply(&state, &new)).ok();
                        }
                        Update::Policy { empty } => {
                            gui.queue(move |mut object| object.as_mut().set_policy_empty(empty))
                                .ok();
                        }
                        Update::Devices(devices) => {
                            let new = rows(&devices, &ids);
                            gui.queue(move |object| object.replace(&new)).ok();
                        }
                        Update::Rules(result) => {
                            active::listed(&result);
                            rules::listed(&result, &ids);
                        }
                        Update::Removed { removal, outcome } => rules::removed(removal, outcome),
                        Update::Finished { request, outcome } => {
                            if matches!(request.action, Action::AllowAlways { .. }) {
                                // before the listing that follows the request
                                active::allow_always_ended(!matches!(
                                    outcome,
                                    Outcome::Busy
                                        | Outcome::Gone
                                        | Outcome::NeedsConfirmation { .. }
                                ));
                            }
                            gui.queue(move |object| object.finish(&request, &outcome))
                                .ok();
                        }
                        Update::Protection {
                            now,
                            baseline,
                            helper,
                        } => {
                            let protection = Protection::of(now, baseline);
                            let guarded = Protection::baseline_guarded(baseline);
                            gui.queue(move |object| {
                                object.protection_read(protection, guarded, helper);
                            })
                            .ok();
                        }
                        Update::Protected { request, outcome } => {
                            gui.queue(move |object| object.protected(&request, &outcome))
                                .ok();
                        }
                        // the keeper hears it above
                        Update::LetIn { .. } | Update::LetInBlocked(_) => {}
                        Update::Plugged { device } => {
                            let row = Row::new(&device, &ids);
                            gui.queue(move |object| object.plugged(&row)).ok();
                        }
                        Update::Blocked {
                            device,
                            second_keyboard,
                        } => {
                            let handle = device.handle;
                            gui.queue(move |object| object.blocked(handle, second_keyboard))
                                .ok();
                        }
                    }
                }));
            });
        if let Err(error) = spawned {
            log::error!("cannot start the connection thread: {error}");
        }
    }
}
