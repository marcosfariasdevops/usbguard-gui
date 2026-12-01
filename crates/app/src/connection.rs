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
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QVariant,
};
use futures_channel::mpsc::{UnboundedSender, unbounded};
use usbguard_gui_core::connection::{Command, State, Update, run_with};
use usbguard_gui_core::daemon::{DeviceHandle, SystemBus};
use usbguard_gui_core::devices::{Action, Change, Outcome, Request, Row, UsbIds, diff, rows};

use crate::rules;

/// `Qt::UserRole`, where a model's own roles start.
const USER_ROLE: i32 = 0x0100;

/// The role names the QML delegates read, in role order.
const ROLES: [&str; 13] = [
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
        /// no rules; `busy` is true while a device action waits for its password prompt.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, state)]
        #[qproperty(QString, detail)]
        #[qproperty(i32, device_count)]
        #[qproperty(bool, policy_empty)]
        #[qproperty(bool, busy)]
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

        /// Try to connect now.
        #[qinvokable]
        fn retry(self: &DaemonConnection);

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

pub struct DaemonConnectionRust {
    state: QString,
    detail: QString,
    device_count: i32,
    policy_empty: bool,
    busy: bool,
    rows: Vec<Row>,
    next_ticket: u64,
    commands: Option<UnboundedSender<Command>>,
}

impl Default for DaemonConnectionRust {
    fn default() -> Self {
        Self {
            state: QString::from(State::Connecting.key()),
            detail: QString::default(),
            device_count: 0,
            policy_empty: false,
            busy: false,
            rows: Vec::new(),
            next_ticket: 0,
            commands: None,
        }
    }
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

    fn allow(self: Pin<&mut Self>, handle: i32) {
        self.act(handle, Action::Allow, false);
    }

    fn block(self: Pin<&mut Self>, handle: i32, confirmed: bool) {
        self.act(handle, Action::Block, confirmed);
    }

    fn allow_always(self: Pin<&mut Self>, handle: i32, only_port: bool) {
        self.act(handle, Action::AllowAlways { only_port }, false);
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
        if *self.busy() {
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
        if self.send_command(Command::Act(request)) {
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
        self.replace(new);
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
        self.set_device_count(count);
    }

    fn finish(mut self: Pin<&mut Self>, request: &Request, outcome: &Outcome) {
        log::info!("device action {:?}: {}", request.action, outcome.key());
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
        self.as_mut().rust_mut().commands = Some(commands);
        let gui = self.qt_thread();
        let spawned = thread::Builder::new()
            .name("usbguard-connection".to_owned())
            .spawn(move || {
                // read here, off the GUI thread; a missing file only means fewer names
                let ids = UsbIds::load();
                let bus = SystemBus::new();
                futures_executor::block_on(run_with(&bus, receiver, |update| {
                    // why: a failed queue means the object is gone, and nobody is left to tell
                    match update {
                        Update::State(state) => {
                            let new = if let State::Connected { devices } = &state {
                                rows(devices, &ids)
                            } else {
                                rules::cleared();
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
                        Update::Rules(result) => rules::listed(&result, &ids),
                        Update::Removed { removal, outcome } => rules::removed(removal, outcome),
                        Update::Finished { request, outcome } => {
                            gui.queue(move |object| object.finish(&request, &outcome))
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
