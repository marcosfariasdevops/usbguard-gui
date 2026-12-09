//! Fakes of what the session runs on, for the session's own tests and for a frontend's tests with
//! no toolkit (ADR 0024): the Helper's clock, `ReadState` and `StateChanged` over core's fake bus
//! and Helper (`usbguard_gui_core::connection::fake`), the Helper's preset store kept in memory, and
//! a desktop that records what the session showed through the seam. Built for the session's tests
//! and with the `fake` feature, which no release build enables.

use std::future::{Future, ready};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use usbguard_gui_core::activity::activity_path;
use usbguard_gui_core::apply::Store;
use usbguard_gui_core::connection::fake::Held;
use usbguard_gui_core::daemon::{Daemon, PolicyRule};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::presets::{Preset, Saved, presets_dir};
use usbguard_gui_core::protect::HelperState;
use usbguard_gui_core::store::Dirs;

pub use crate::desktop::fake::{FakeDesktop, Part, Shown};
pub use usbguard_gui_core::connection::fake::FakeBus;

use crate::desktop::Desktop;
use crate::{Changes, Clock, Error, HelperLink, Launch, Parts, SavedStore, ServiceParts};

fn held(bus: &FakeBus) -> MutexGuard<'_, Held> {
    bus.held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Helper's clock, which the session reads too: the test moves it (`Held::now`).
pub struct FakeClock(pub FakeBus);

impl Clock for FakeClock {
    fn now(&self) -> u64 {
        held(&self.0).now
    }
}

/// `ReadState`, `Settle` and `SetActivePreset` over the fake Helper's hold; `StateChanged` each
/// time the test sends on the sender [`FakeLink::new`] gives it.
pub struct FakeLink {
    bus: FakeBus,
    changes: Mutex<Option<UnboundedReceiver<()>>>,
    /// The Helper's store, when the link checks what it is asked to make active.
    store: Option<Arc<dyn SavedStore>>,
}

impl FakeLink {
    /// The link to `bus`'s Helper, and the sender of its `StateChanged`.
    #[must_use]
    pub fn new(bus: &FakeBus) -> (Self, UnboundedSender<()>) {
        let (state_changed, changes) = unbounded();
        let link = Self {
            bus: bus.clone(),
            changes: Mutex::new(Some(changes)),
            store: None,
        };
        (link, state_changed)
    }

    /// This link with the Helper's `store`: as the Helper does, it makes active only a saved preset that
    /// equals the live policy, and refuses any other.
    #[must_use]
    pub fn with_store(self, store: Arc<dyn SavedStore>) -> Self {
        Self {
            store: Some(store),
            ..self
        }
    }
}

impl HelperLink for FakeLink {
    fn read(&self) -> impl Future<Output = Result<HelperState, Error>> {
        ready(if self.bus.bus().helper.is_none() {
            Err(Error::Other("no helper".to_owned()))
        } else {
            Ok(held(&self.bus).state.clone())
        })
    }

    fn settle(&self) -> impl Future<Output = Result<(), Error>> {
        held(&self.bus).settle();
        ready(Ok(()))
    }

    async fn set_active_preset(&self, id: &str) -> Result<(), Error> {
        if let Some(store) = &self.store {
            let live = self.bus.fake.list_rules(None).await?;
            let saved = store.read()?.map_or_default(|saved| saved.presets);
            if !saved
                .iter()
                .any(|preset| preset.id() == id && equal(preset, &live))
            {
                return Err(Error::Refused(format!(
                    "notFound: {id} is no saved preset that equals the live policy"
                )));
            }
        }
        held(&self.bus).state.active_preset = Some(id.to_owned());
        Ok(())
    }

    fn changes(&self) -> impl Future<Output = Result<Changes, Error>> {
        let changes = self
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| Error::Other("followed twice".to_owned()));
        ready(changes.map(|changes| -> Changes { Box::pin(changes) }))
    }
}

/// Whether `preset` holds the rules `live`, in their order, and nothing the parser does not understand.
fn equal(preset: &Preset, live: &[PolicyRule]) -> bool {
    preset.unparsed_count() == 0
        && preset.rule_count() == live.len()
        && preset
            .rules()
            .zip(live)
            .all(|(rule, line)| line.rule.same_as(rule))
}

/// The Helper's preset store (ADR 0020), kept in memory: `None` is no store at all.
#[derive(Default)]
pub struct FakeStore {
    /// Each saved preset's id, name and text.
    saved: Mutex<Option<Vec<(String, String, String)>>>,
    next: AtomicU32,
    /// A read fails, as when the Helper does not answer.
    unreadable: AtomicBool,
}

impl FakeStore {
    /// A store that holds `presets`, each an id, a name and a text.
    #[must_use]
    pub fn with(presets: &[(&str, &str, &str)]) -> Self {
        let saved = presets
            .iter()
            .map(|(id, name, text)| ((*id).to_owned(), (*name).to_owned(), (*text).to_owned()))
            .collect();
        Self {
            saved: Mutex::new(Some(saved)),
            next: AtomicU32::new(0),
            unreadable: AtomicBool::new(false),
        }
    }

    /// Whether the store can be read from now on: while it cannot, a read fails the way one does when the
    /// Helper does not answer.
    pub fn set_readable(&self, readable: bool) {
        self.unreadable.store(!readable, Ordering::Relaxed);
    }

    /// The names of the saved presets, in the order they were saved.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flatten()
            .map(|(_, name, _)| name.clone())
            .collect()
    }
}

impl SavedStore for FakeStore {
    fn read(&self) -> Result<Option<Saved>, Error> {
        if self.unreadable.load(Ordering::Relaxed) {
            return Err(Error::Other("the store does not answer".to_owned()));
        }
        let saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(saved.as_ref().map(|list| {
            let mut presets: Vec<Preset> = list
                .iter()
                .map(|(id, name, text)| Preset::from_text(id, name, text))
                .collect();
            presets.sort_by(|a, b| a.name().cmp(b.name()));
            Saved {
                presets,
                damaged: Vec::new(),
            }
        }))
    }

    fn save(&self, id: &str, name: &str, text: &str) -> Result<String, Error> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let list = saved.as_mut().ok_or(Error::NotRunning)?;
        let id = if id.is_empty() {
            format!("saved-{}", self.next.fetch_add(1, Ordering::Relaxed) + 1)
        } else {
            id.to_owned()
        };
        list.retain(|(kept, _, _)| *kept != id);
        list.push((id.clone(), name.to_owned(), text.to_owned()));
        Ok(id)
    }

    fn rename(&self, id: &str, name: &str) -> Result<(), Error> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let list = saved.as_mut().ok_or(Error::NotRunning)?;
        for entry in list.iter_mut().filter(|(kept, _, _)| kept == id) {
            name.clone_into(&mut entry.1);
        }
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<(), Error> {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        let list = saved.as_mut().ok_or(Error::NotRunning)?;
        list.retain(|(kept, _, _)| kept != id);
        Ok(())
    }
}

/// The services on `bus` with `store`, and their files in `dirs` as a real session keeps them
/// there (`ServiceParts::system`): the preset drafts, the state file and the journal.
#[must_use]
pub fn services(bus: &FakeBus, store: Arc<dyn SavedStore>, dirs: &Dirs) -> ServiceParts<FakeBus> {
    let bus = bus.clone();
    ServiceParts {
        bus: Box::new(move || bus.clone()),
        store,
        presets_dir: presets_dir(dirs),
        state_file: dirs.state(),
        journal: Store::in_state_dir(dirs),
    }
}

/// No directories: every file is kept in memory, or not kept.
#[must_use]
pub const fn no_dirs() -> Dirs {
    Dirs {
        config: None,
        state: None,
        data: None,
    }
}

/// The services of a test that does not look at them: no files and an empty store.
#[must_use]
pub fn without_files(bus: &FakeBus) -> ServiceParts<FakeBus> {
    services(bus, Arc::new(FakeStore::default()), &no_dirs())
}

/// How long a session on [`parts`] waits for a status icon: long enough for a fake to show one.
pub const ICON_WAIT: Duration = Duration::from_millis(300);

/// A session's parts on `bus`, its Helper and its clock, with `desktop` and `launch`, the
/// services on `store`, and the files in `dirs` where a real session keeps them
/// ([`Parts::system`]); [`no_dirs`] keeps them in memory. The clocks are quick (a tick every
/// 10 ms) and the rule listing comes only when asked for. Also returns the sender of the Helper's
/// `StateChanged`.
#[must_use]
pub fn parts(
    bus: &FakeBus,
    desktop: Desktop,
    launch: Launch,
    store: Arc<dyn SavedStore>,
    dirs: &Dirs,
) -> (Parts<FakeBus, FakeLink>, UnboundedSender<()>) {
    let (helper, state_changed) = FakeLink::new(bus);
    let helper = helper.with_store(Arc::clone(&store));
    let parts = Parts {
        connector: bus.clone(),
        helper,
        clock: Box::new(FakeClock(bus.clone())),
        usb_ids: UsbIds::default,
        sys: "/nonexistent".into(),
        ports_file: dirs.ports(),
        activity_file: activity_path(dirs),
        settings_file: dirs.settings(),
        desktop,
        launch,
        icon_wait: ICON_WAIT,
        action_wait: crate::ACTION_WAIT,
        tick: Duration::from_millis(10),
        listing_every: Duration::from_secs(3600),
        services: services(bus, store, dirs),
    };
    (parts, state_changed)
}
