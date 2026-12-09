//! What the scenario's steps share: the frontend's directories, the fake daemon with its Helper, a
//! session started on them and the waits on the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use usbguard_gui_core::connection::fake::FakeBus;
use usbguard_gui_core::daemon::{FakeDaemon, PluggedDevice};
use usbguard_gui_core::rule::parse_rule;
use usbguard_gui_core::store::Dirs;
use usbguard_gui_headless::Headless;
use usbguard_gui_session::fake::{FakeDesktop, FakeStore, Shown, parts};
use usbguard_gui_session::{
    Answer, Event, Identity, PresetAction, PresetsEvent, PresetsView, Rules, StartUp, start_up,
};

pub const START: u64 = 1_800_000_000;
/// A guard against a hang, never the rule under test: far longer than a loaded machine needs.
pub const WAIT: Duration = Duration::from_secs(60);

pub const IDENTITY: Identity = Identity {
    app_id: "dev.marcosfarias.UsbguardGui.Headless",
    binary: "usbguard-gui-headless",
    dir_name: "usbguard-gui-headless",
};

/// The frontend's directories (config, state, data) in a temporary directory of the step's own,
/// removed at the end. A second [`Frontend`] on the same home is the app started again.
pub struct Home(PathBuf);

impl Home {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let home = std::env::temp_dir().join(format!(
            "usbguard-gui-headless-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&home).unwrap();
        Self(home)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn dirs(&self) -> Dirs {
        let xdg = ["config", "state", "data"].map(|dir| Some(self.0.join(dir).into_os_string()));
        Dirs::under(xdg, None, IDENTITY.dir_name)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A daemon that holds `rules` and has a keyboard connected, with a mouse beside it, the Helper
/// when `helper`, and the Helper's clock at [`START`].
pub fn bus(helper: bool, rules: &[&str]) -> FakeBus {
    let bus = if rules.is_empty() {
        FakeBus::new(true, true)
    } else {
        let rules = rules.iter().map(|text| parse_rule(text).unwrap()).collect();
        FakeBus::new(true, true).with_fake(FakeDaemon::new().with_rule_file(rules))
    };
    bus.bus().helper = helper.then_some(true);
    bus.bus().other_inputs = 1;
    bus.held.lock().unwrap().now = START;
    let _keyboard = bus
        .fake
        .plug(PluggedDevice::new(0x046d, 0xc31c, "Keyboard"));
    bus
}

/// A frontend with no toolkit, running the session on the fakes.
pub struct Frontend {
    pub ui: Headless,
    pub desktop: FakeDesktop,
}

impl Frontend {
    /// Starts up as a frontend's main does and waits for the window to show.
    pub fn start(home: &Home, bus: &FakeBus, store: Arc<FakeStore>) -> Self {
        Self::start_on(home, bus, store, None)
    }

    /// As [`Frontend::start`], with the ports read from the sysfs tree at `sys`.
    pub fn start_on(home: &Home, bus: &FakeBus, store: Arc<FakeStore>, sys: Option<&Path>) -> Self {
        Self::start_with(home, bus, store, sys, true)
    }

    /// As [`Frontend::start`] for a frontend that runs with no status icon, as the GNOME one does:
    /// the desktop has none and the launch says so.
    pub fn start_without_icon(home: &Home, bus: &FakeBus, store: Arc<FakeStore>) -> Self {
        Self::start_with(home, bus, store, None, false)
    }

    fn start_with(
        home: &Home,
        bus: &FakeBus,
        store: Arc<FakeStore>,
        sys: Option<&Path>,
        icon: bool,
    ) -> Self {
        let desktop = FakeDesktop::default();
        let StartUp::Run(started) = start_up(&IDENTITY, desktop.desktop(icon), !icon) else {
            panic!("start-up did not run");
        };
        let (mut parts, _state_changed) =
            parts(bus, started.desktop, started.launch, store, &home.dirs());
        if let Some(sys) = sys {
            sys.clone_into(&mut parts.sys);
        }
        let mut frontend = Self {
            ui: Headless::start(parts),
            desktop,
        };
        frontend.until("the window to show", |event| {
            matches!(event, Event::Window(_)).then_some(())
        });
        assert!(frontend.ui.window().shown);
        frontend
    }

    /// Waits until the Helper is known, as it is to a user who has the window open.
    pub fn helper_known(&mut self) {
        if !self
            .ui
            .seen()
            .iter()
            .any(|event| matches!(event, Event::Helper(Some(_))))
        {
            self.until("the Helper", |event| {
                matches!(event, Event::Helper(Some(_))).then_some(())
            });
        }
    }

    /// The first event since the last mark that `wanted` takes; fails the step after [`WAIT`].
    pub fn until<T>(&mut self, what: &str, wanted: impl Fn(&Event) -> Option<T>) -> T {
        self.ui
            .until(WAIT, wanted)
            .unwrap_or_else(|| panic!("no {what} within {WAIT:?}; seen: {:#?}", self.ui.seen()))
    }

    /// Runs the UI thread until the fake desktop shows what `wanted` takes, after the first
    /// `from` things it showed.
    pub fn shown(&mut self, from: usize, wanted: impl Fn(&Shown) -> bool) {
        let end = Instant::now() + WAIT;
        while Instant::now() < end {
            if self.desktop.shown()[from..].iter().any(&wanted) {
                return;
            }
            self.ui.run_for(Duration::from_millis(50));
        }
        panic!("not shown; shown: {:#?}", self.desktop.shown());
    }

    /// The presets as the last [`PresetsEvent::Library`] showed them.
    pub fn latest_library(&self) -> PresetsView {
        self.ui
            .seen()
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Presets(PresetsEvent::Library(view)) => Some(view.clone()),
                _ => None,
            })
            .expect("a library was shown")
    }

    /// Waits for the presets to be shown as `wanted` takes them: as they are now, or as the next
    /// change shows them.
    pub fn library(&mut self, what: &str, wanted: impl Fn(&PresetsView) -> bool) -> PresetsView {
        let shown = self
            .ui
            .seen()
            .iter()
            .any(|e| matches!(e, Event::Presets(PresetsEvent::Library(_))));
        if shown && wanted(&self.latest_library()) {
            return self.latest_library();
        }
        self.until(what, |event| match event {
            Event::Presets(PresetsEvent::Library(view)) if wanted(view) => Some(view.clone()),
            _ => None,
        })
    }

    /// How a change of the library ended: the preset it made or changed, and the answer.
    pub fn done(&mut self, action: PresetAction) -> (String, Answer) {
        self.until(&format!("{action:?}"), |event| match event {
            Event::Presets(PresetsEvent::Done {
                action: done,
                id,
                answer,
            }) if *done == action => Some((id.clone(), answer.clone())),
            _ => None,
        })
    }

    /// The rules the daemon holds now, as written: the session lists them again.
    pub fn live_rules(&mut self) -> Vec<String> {
        self.ui.mark();
        self.ui.session().refresh_rules();
        self.until("the rules listed", |event| match event {
            Event::Rules(Rules::Listed { lines, .. }) => {
                Some(lines.iter().map(|line| line.text.clone()).collect())
            }
            _ => None,
        })
    }
}

impl Drop for Frontend {
    fn drop(&mut self) {
        self.ui.session().stop();
    }
}
