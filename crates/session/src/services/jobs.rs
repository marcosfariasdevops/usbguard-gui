//! The jobs the services run against the daemon, each on a thread of its own with a bus of its
//! own: it connects only when the bus says the daemon runs (ADR 0004), so it never starts it or
//! disturbs the connection loop. A change goes through the Helper, one password prompt, whenever
//! it is installed, and otherwise to the daemon, one prompt per write (ADR 0015).

use usbguard_gui_core::active::{self, Review};
use usbguard_gui_core::apply::{self, Outcome, Resolution, Store, Via};
use usbguard_gui_core::connection::Connector;
use usbguard_gui_core::daemon::{Device, DeviceHandle};
use usbguard_gui_core::devices::UsbIds;
use usbguard_gui_core::editor::Surroundings;
use usbguard_gui_core::first_run::{self, Candidate, Failure, Interrupted};
use usbguard_gui_core::presets::{self, Preset};

use futures_executor::block_on;

/// What the services ask of the daemon; each call blocks until it is answered.
pub trait Jobs: Send + Sync {
    /// The connected devices to choose from while the policy is empty.
    ///
    /// # Errors
    /// [`first_run::load`]'s.
    fn candidates(&self, ids: &UsbIds) -> Result<Vec<Candidate>, Failure>;

    /// The dry run of writing the rules for `chosen`.
    ///
    /// # Errors
    /// [`first_run::review`]'s.
    fn review_choice(
        &self,
        ids: &UsbIds,
        chosen: &[DeviceHandle],
    ) -> Result<first_run::Review, Failure>;

    /// Writes the rules for `chosen`; `label` goes with `ApplyRules` and is not shown (ADR 0020).
    ///
    /// # Errors
    /// [`first_run::generate`]'s.
    fn generate(
        &self,
        ids: &UsbIds,
        journal: &Store,
        label: &str,
        chosen: &[DeviceHandle],
    ) -> Result<Outcome, Failure>;

    /// The change an interrupted write left, if any.
    ///
    /// # Errors
    /// [`first_run::interrupted`]'s.
    fn interrupted(&self, ids: &UsbIds, journal: &Store) -> Result<Option<Interrupted>, Failure>;

    /// Settles an interrupted change the way `resolution` says; finishing an apply of the saved
    /// preset `preset` goes through the Helper as that preset's apply.
    ///
    /// # Errors
    /// [`first_run::settle`]'s.
    fn settle(
        &self,
        ids: &UsbIds,
        journal: &Store,
        change: (&str, Option<&str>, Resolution, bool),
    ) -> Result<Outcome, Failure>;

    /// What applying `preset` would do.
    ///
    /// # Errors
    /// [`active::review`]'s.
    fn review_preset(&self, preset: &Preset) -> Result<Review, active::Failure>;

    /// Moves the live policy to `preset`: as a saved preset of the Helper's store when `stored`.
    ///
    /// # Errors
    /// [`active::apply`]'s.
    fn apply_preset(
        &self,
        journal: &Store,
        preset: &Preset,
        stored: bool,
        confirmed: bool,
    ) -> Result<Outcome, active::Failure>;

    /// The connected devices and the default for unknown devices, for the lock-out guard of an
    /// edit; `None` when they cannot be read.
    fn surroundings(&self) -> Option<Surroundings>;

    /// The devices connected now, for a preset made from them.
    ///
    /// # Errors
    /// What opening the daemon and listing the devices fail with.
    fn connected(&self) -> Result<Vec<Device>, Failure>;
}

/// The jobs on the buses `bus` makes, one for each job.
pub struct Reach<C> {
    bus: Box<dyn Fn() -> C + Send + Sync>,
}

impl<C> Reach<C> {
    #[must_use]
    pub fn new(bus: Box<dyn Fn() -> C + Send + Sync>) -> Self {
        Self { bus }
    }
}

/// How the Helper is asked: a saved preset by its id, which it reads from its store itself, or
/// rules it is sent.
fn via(stored: bool, preset: &Preset) -> Via<'_> {
    if stored {
        Via::Preset(preset.id())
    } else {
        Via::Rules(preset.name())
    }
}

impl<C> Jobs for Reach<C>
where
    C: Connector,
    C::Helper: apply::Helper,
{
    fn candidates(&self, ids: &UsbIds) -> Result<Vec<Candidate>, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            first_run::load(&daemon, ids).await
        })
    }

    fn review_choice(
        &self,
        ids: &UsbIds,
        chosen: &[DeviceHandle],
    ) -> Result<first_run::Review, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            let helper = bus.helper().await.is_some();
            first_run::review(&daemon, ids, bus.other_inputs(), helper, chosen).await
        })
    }

    fn generate(
        &self,
        ids: &UsbIds,
        journal: &Store,
        label: &str,
        chosen: &[DeviceHandle],
    ) -> Result<Outcome, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            let helper = bus.helper().await;
            first_run::generate(
                &daemon,
                journal,
                ids,
                bus.other_inputs(),
                (helper.as_ref(), label),
                chosen,
            )
            .await
        })
    }

    fn interrupted(&self, ids: &UsbIds, journal: &Store) -> Result<Option<Interrupted>, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            let helper = bus.helper().await.is_some();
            first_run::interrupted(&daemon, journal, ids, bus.other_inputs(), helper).await
        })
    }

    fn settle(
        &self,
        ids: &UsbIds,
        journal: &Store,
        (label, preset, resolution, confirmed): (&str, Option<&str>, Resolution, bool),
    ) -> Result<Outcome, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            let helper = bus.helper().await;
            first_run::settle(
                &daemon,
                journal,
                ids,
                bus.other_inputs(),
                (helper.as_ref(), label, preset),
                resolution,
                confirmed,
            )
            .await
        })
    }

    fn review_preset(&self, preset: &Preset) -> Result<Review, active::Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus)
                .await
                .map_err(active::Failure::Change)?;
            let helper = bus.helper().await.is_some();
            active::review(&daemon, preset, bus.other_inputs(), helper).await
        })
    }

    fn apply_preset(
        &self,
        journal: &Store,
        preset: &Preset,
        stored: bool,
        confirmed: bool,
    ) -> Result<Outcome, active::Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus)
                .await
                .map_err(active::Failure::Change)?;
            let helper = bus.helper().await;
            active::apply(
                &daemon,
                journal,
                bus.other_inputs(),
                (helper.as_ref(), via(stored, preset)),
                preset,
                confirmed,
            )
            .await
        })
    }

    fn surroundings(&self) -> Option<Surroundings> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await.ok()?;
            Surroundings::read(&daemon, bus.other_inputs()).await.ok()
        })
    }

    fn connected(&self) -> Result<Vec<Device>, Failure> {
        block_on(async {
            let bus = (self.bus)();
            let daemon = first_run::open(&bus).await?;
            Ok(presets::from_connected(&daemon).await?)
        })
    }
}
