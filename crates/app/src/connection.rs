//! The daemon connection as a `QObject`: `usbguard_gui_core::connection::run` on its own thread, its
//! states queued onto the GUI thread as property changes. The pattern every bridge follows: the
//! logic and the blocking waits live in `core`, off the GUI thread; this file only converts and
//! forwards, and nothing here ever waits on D-Bus.

// why: clippy flags the boxed Rust struct in the code cxx-qt generates for the QObject, which is not ours to change
#![allow(clippy::unnecessary_box_returns)]

use core::pin::Pin;
use std::thread;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use futures_channel::mpsc::{UnboundedSender, unbounded};
use usbguard_gui_core::connection::{Command, State, run};
use usbguard_gui_core::daemon::SystemBus;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// Whether USBGuard can be reached. `state` is one of `connecting`, `connected`, `notRunning`,
        /// `notInstalled`, `incompatible` and `error`; `detail` is the system's text for the last two.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, state)]
        #[qproperty(QString, detail)]
        #[qproperty(i32, device_count)]
        type DaemonConnection = super::DaemonConnectionRust;

        /// Try to connect now.
        #[qinvokable]
        fn retry(self: &DaemonConnection);
    }

    impl cxx_qt::Threading for DaemonConnection {}
    impl cxx_qt::Initialize for DaemonConnection {}
}

pub struct DaemonConnectionRust {
    state: QString,
    detail: QString,
    device_count: i32,
    commands: Option<UnboundedSender<Command>>,
}

impl Default for DaemonConnectionRust {
    fn default() -> Self {
        Self {
            state: QString::from(State::Connecting.key()),
            detail: QString::default(),
            device_count: 0,
            commands: None,
        }
    }
}

impl ffi::DaemonConnection {
    fn retry(&self) {
        if let Some(commands) = &self.rust().commands {
            // why: a send fails only when the thread has ended, and then there is nothing to retry
            commands.unbounded_send(Command::Retry).ok();
        }
    }

    /// Runs on the GUI thread, queued by the connection thread.
    fn apply(mut self: Pin<&mut Self>, state: &State) {
        // Counts and kinds only: a device serial is never logged.
        match state {
            State::Connected { devices } => {
                log::info!("connected to USBGuard, {} devices", devices.len());
            }
            State::Error(why) | State::Incompatible(why) => log::warn!("{}: {why}", state.key()),
            _ => log::info!("{}", state.key()),
        }
        let count = match state {
            State::Connected { devices } => i32::try_from(devices.len()).unwrap_or(i32::MAX),
            _ => 0,
        };
        self.as_mut().set_state(QString::from(state.key()));
        self.as_mut().set_detail(QString::from(state.detail()));
        self.set_device_count(count);
    }
}

impl cxx_qt::Initialize for ffi::DaemonConnection {
    fn initialize(mut self: Pin<&mut Self>) {
        let (commands, receiver) = unbounded();
        self.as_mut().rust_mut().commands = Some(commands);
        let gui = self.qt_thread();
        let spawned = thread::Builder::new()
            .name("usbguard-connection".to_owned())
            .spawn(move || {
                let bus = SystemBus::new();
                futures_executor::block_on(run(&bus, receiver, |state| {
                    // why: a failed queue means the object is gone, and nobody is left to tell
                    gui.queue(move |object| object.apply(&state)).ok();
                }));
            });
        if let Err(error) = spawned {
            log::error!("cannot start the connection thread: {error}");
        }
    }
}
