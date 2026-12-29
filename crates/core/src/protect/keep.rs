//! What the Helper keeps (ADR 0025): the Paused hold, in `/run/usbguard-gui/hold.toml`, and the
//! active preset, the key `active-preset` of `/var/lib/usbguard-gui/state.toml`. Both root's alone
//! ([`RootFile`]).
//!
//! The Helper starts Paused behind its own prompt ([`pause`]): it writes the hold, has systemd
//! schedule the end ([`Reach::schedule`]) and only then lets unknown devices in. At the deadline
//! systemd starts `usbguard-gui-end-paused.service`, which calls [`end_paused`]. Every method that
//! acts on the hold first compares the daemon's two parameters with the values the hold made
//! ([`judge`]): a Paused past its deadline is ended then, and a hold the daemon has left (it
//! restarted, or something else set the parameters) is dropped. Changes to the hold are made one at
//! a time ([`Keeping`]'s lock), never while a password prompt is open.
//!
//! The order of [`pause`] is `ApplyRules`'s (ADR 0019): polkit without a prompt first, then the
//! checks, then the prompt, then the checks again and the change. Every other method asks polkit
//! before it reads the hold, the store or the daemon.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::lock::{Mutex, MutexGuard};
use serde::{Deserialize, Serialize};

use super::root_file::RootFile;
use super::{Authority, Configured, Details, HelperState, Reach, permitted};
use crate::active::equals;
use crate::daemon::{
    Daemon, DeviceTarget, Error, InsertedDevicePolicy, Parameter, ParameterName, Result,
};
use crate::presets::{PresetStore, STATE_DIRECTORY};
use crate::protection::{Hold, PAUSE_CHOICES, PAUSE_UNTIL_LOGOUT, Values, hold_for, values_of};
use crate::rule::{Rule, Target};
use crate::store::{Document, parse};

/// Where the hold lives: it describes the running daemon, and a reboot clears both.
pub const RUN_DIRECTORY: &str = "/run/usbguard-gui";
/// The hold's file in [`RUN_DIRECTORY`].
pub const HOLD_FILE: &str = "hold.toml";
/// The Helper's state file in its state directory, beside the presets.
pub const STATE_FILE: &str = "state.toml";

/// The polkit action for reading the state: yes for the active session, no otherwise.
pub const READ_STATE_ACTION: &str = "dev.marcosfarias.UsbguardGui.read-state";
/// The polkit action for starting Paused: `auth_admin` for the active session, no otherwise, never
/// kept.
pub const PAUSE_ACTION: &str = "dev.marcosfarias.UsbguardGui.pause";
pub(super) const LOGOUT_PAUSE_ACTION: &str = "dev.marcosfarias.UsbguardGui.pause-until-logout";

/// The hold as its file holds it.
impl Document for Hold {
    const VERSION: i64 = 1;
}

/// The Helper's state file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Stored {
    version: i64,
    /// The id of the active preset, a saved preset's.
    active_preset: Option<String>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            active_preset: None,
        }
    }
}

impl Document for Stored {
    const VERSION: i64 = 1;
}

/// The hold's text in its file: the hold and its `version`.
fn hold_text(hold: &Hold) -> Result<String> {
    let mut table = toml::Table::try_from(hold).map_err(|e| Error::Other(e.to_string()))?;
    table.insert("version".to_owned(), toml::Value::Integer(Hold::VERSION));
    toml::to_string(&table).map_err(|e| Error::Other(e.to_string()))
}

/// The hold and the state file, and the lock that makes changes to the hold one at a time.
pub struct Keeping {
    hold: RootFile,
    state: RootFile,
    lock: Mutex<()>,
    /// Something a frontend reads changed since [`Keeping::take_changed`] last looked.
    changed: AtomicBool,
}

impl Keeping {
    /// The files in `run` and `state`, both directories owned by `owner`.
    #[must_use]
    pub fn new(run: impl Into<PathBuf>, state: impl Into<PathBuf>, owner: u32) -> Self {
        Self {
            hold: RootFile::new(run, HOLD_FILE, owner),
            state: RootFile::new(state, STATE_FILE, owner),
            lock: Mutex::new(()),
            changed: AtomicBool::new(false),
        }
    }

    /// The machine's: [`RUN_DIRECTORY`] and the Helper's state directory, owned by root.
    #[must_use]
    pub fn system() -> Self {
        Self::new(RUN_DIRECTORY, STATE_DIRECTORY, 0)
    }

    /// Whether the hold or the active preset changed since this was last asked, so the Helper
    /// emits `StateChanged`.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }

    fn note_change(&self) {
        self.changed.store(true, Ordering::Release);
    }

    /// Waits for the other changes to the hold to end.
    async fn locked(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().await
    }

    /// The hold, if there is one. A file that does not read as a hold, or that a newer version
    /// wrote, is no hold: the next write replaces it.
    ///
    /// # Errors
    /// A directory or a file that is not root's alone; one that cannot be read.
    pub fn load(&self) -> Result<Option<Hold>> {
        let Some(text) = self.hold.read()? else {
            return Ok(None);
        };
        match parse::<Hold>(&text) {
            Ok(hold) => Ok(Some(hold)),
            Err(problem) => {
                log::warn!(
                    "the hold is not used: {}: {}",
                    problem.key(),
                    problem.detail()
                );
                Ok(None)
            }
        }
    }

    /// Writes `hold`, or removes the file when there is none.
    fn store(&self, hold: Option<&Hold>) -> Result<()> {
        match hold {
            Some(hold) => self.hold.write(&hold_text(hold)?)?,
            None => self.hold.remove()?,
        }
        self.note_change();
        Ok(())
    }

    fn stored(&self) -> Result<Stored> {
        match self.state.read()? {
            None => Ok(Stored::default()),
            Some(text) => parse::<Stored>(&text).or_else(|problem| {
                log::warn!(
                    "the state file is not used: {}: {}",
                    problem.key(),
                    problem.detail()
                );
                Ok(Stored::default())
            }),
        }
    }

    /// The id of the active preset, if there is one.
    ///
    /// # Errors
    /// As [`Keeping::load`].
    pub fn active_preset(&self) -> Result<Option<String>> {
        Ok(self.stored()?.active_preset)
    }

    /// Makes `id` the active preset, or none.
    fn set_active(&self, id: Option<&str>) -> Result<()> {
        let mut stored = self.stored()?;
        if stored.active_preset.as_deref() == id {
            return Ok(());
        }
        stored.active_preset = id.map(str::to_owned);
        stored.version = Stored::VERSION;
        let text = toml::to_string(&stored).map_err(|e| Error::Other(e.to_string()))?;
        self.state.write(&text)?;
        self.note_change();
        Ok(())
    }

    /// The preset `id` was applied through the Helper: it is the active one now.
    pub(super) fn applied(&self, id: &str) {
        if let Err(error) = self.set_active(Some(id)) {
            log::warn!("the active preset is not noted: {error}");
        }
    }

    /// The preset `id` was deleted: it is no longer the active one.
    pub(super) fn deleted(&self, id: &str) {
        let cleared = self.active_preset().and_then(|active| match active {
            Some(active) if active == id => self.set_active(None),
            _ => Ok(()),
        });
        if let Err(error) = cleared {
            log::warn!("the deleted preset is still noted as active: {error}");
        }
    }
}

/// What to do about a hold, given the daemon's values now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It stands.
    Keep,
    /// It is a Paused past its deadline: end it.
    End,
    /// The daemon has left it (or it names no values to go back to): drop it and set nothing.
    Drop,
}

/// What to do about `hold` when the daemon has `now_values` at `now` (seconds since the epoch).
/// A Paused holds while the daemon has its baseline with `ImplicitPolicyTarget=allow`, the screen
/// lock's while it has its baseline with `InsertedDevicePolicy=block`; an ended hold waits for
/// `Settle` whatever the daemon has.
#[must_use]
pub fn judge(hold: &Hold, now_values: Values, now: u64) -> Verdict {
    let Some(baseline) = values_of(hold) else {
        return Verdict::Drop;
    };
    if hold.paused() {
        let paused = Values {
            implicit: DeviceTarget::Allow,
            ..baseline
        };
        return match (
            now_values == paused,
            hold.paused_until.is_some_and(|until| now >= until),
        ) {
            (false, _) => Verdict::Drop,
            (true, true) => Verdict::End,
            (true, false) => Verdict::Keep,
        };
    }
    if hold.screen_lock {
        let locked = Values {
            inserted: InsertedDevicePolicy::Block,
            ..baseline
        };
        return if now_values == locked {
            Verdict::Keep
        } else {
            Verdict::Drop
        };
    }
    Verdict::Keep
}

/// The value ending Paused sets: the baseline's, or the configured one where that is stricter
/// (ADR 0014).
#[must_use]
pub fn end_value(baseline: DeviceTarget, configured: Configured) -> DeviceTarget {
    if configured.permits(Parameter::ImplicitPolicyTarget(baseline)) {
        baseline
    } else {
        configured.implicit
    }
}

/// The daemon's two parameters now.
async fn values_of_daemon<D: Daemon>(daemon: &D) -> Result<Values> {
    let mismatch = || Error::Incompatible("a parameter read as the other one".to_owned());
    let Parameter::InsertedDevicePolicy(inserted) = daemon
        .get_parameter(ParameterName::InsertedDevicePolicy)
        .await?
    else {
        return Err(mismatch());
    };
    let Parameter::ImplicitPolicyTarget(implicit) = daemon
        .get_parameter(ParameterName::ImplicitPolicyTarget)
        .await?
    else {
        return Err(mismatch());
    };
    Ok(Values { inserted, implicit })
}

/// Ends the Paused of `hold`: `ImplicitPolicyTarget` back to [`end_value`]; the hold becomes an
/// ended one and the timer goes. A failed end is noted in the hold (`end-failed`), for systemd to
/// try again. Call with the lock held.
async fn end<R: Reach>(
    reach: &R,
    keeping: &Keeping,
    daemon: Result<&R::Daemon>,
    hold: Hold,
) -> Result<Hold> {
    let baseline =
        values_of(&hold).ok_or_else(|| Error::Refused("the hold names no values".to_owned()))?;
    let change = Parameter::ImplicitPolicyTarget(end_value(baseline.implicit, reach.configured()));
    let result = match daemon {
        // why: the value is the baseline's or the configured one, never allow; checked all the same
        Ok(_) if !permitted(change, DeviceTarget::Block, reach.configured()) => Err(
            Error::Refused("the end of Paused would loosen protection".to_owned()),
        ),
        Ok(daemon) => daemon.set_parameter(change).await.map(|_| ()),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => {
            let ended = Hold {
                paused_until: None,
                logout_session: None,
                ended: Some(reach.now()),
                end_failed: false,
                ..hold
            };
            keeping.store(Some(&ended))?;
            if let Err(error) = reach.unschedule().await {
                log::warn!("the timer that ends Paused is not removed: {error}");
            }
            Ok(ended)
        }
        Err(error) => {
            if !hold.end_failed {
                keeping.store(Some(&Hold {
                    end_failed: true,
                    ..hold
                }))?;
            }
            Err(error)
        }
    }
}

/// A dropped Paused hold whose daemon still lets unknown devices in: `ImplicitPolicyTarget` goes
/// back to the hold's baseline, or the configured value where that is stricter. Only tightens.
async fn tighten_dropped<R: Reach>(reach: &R, daemon: &R::Daemon, hold: &Hold) {
    let configured = reach.configured();
    let target = values_of(hold).map_or(configured.implicit, |baseline| {
        end_value(baseline.implicit, configured)
    });
    let change = Parameter::ImplicitPolicyTarget(target);
    if !permitted(change, DeviceTarget::Allow, configured) {
        return;
    }
    if let Err(error) = daemon.set_parameter(change).await {
        log::warn!("a dropped Paused still lets unknown devices in: {error}");
    }
}

/// The hold once judged against the daemon: a Paused past its deadline ended, a hold the daemon
/// has left dropped (with its timer). Without the daemon, or its values, the hold is left as it is.
/// Call with the lock held.
async fn settled<R: Reach>(
    reach: &R,
    keeping: &Keeping,
    daemon: Result<&R::Daemon>,
) -> Result<Option<Hold>> {
    let Some(hold) = keeping.load()? else {
        return Ok(None);
    };
    let Ok(daemon) = daemon else {
        return Ok(Some(hold));
    };
    let Ok(now_values) = values_of_daemon(daemon).await else {
        return Ok(Some(hold));
    };
    match judge(&hold, now_values, reach.now()) {
        Verdict::Keep => {
            if let Some(session) = &hold.logout_session
                && !reach.session_alive(session).await
            {
                return end(reach, keeping, Ok(daemon), hold).await.map(Some);
            }
            Ok(Some(hold))
        }
        Verdict::Drop => {
            keeping.store(None)?;
            if hold.paused() {
                if let Err(error) = reach.unschedule().await {
                    log::warn!("the timer of a dropped hold is not removed: {error}");
                }
                if now_values.implicit == DeviceTarget::Allow {
                    // nothing is left letting unknown devices in with no timer to end it
                    tighten_dropped(reach, daemon, &hold).await;
                }
            }
            Ok(None)
        }
        Verdict::End => end(reach, keeping, Ok(daemon), hold).await.map(Some),
    }
}

async fn allowed<A: Authority>(authority: &A, sender: &str) -> Result<()> {
    if authority.allows(sender).await? {
        Ok(())
    } else {
        Err(Error::NotAuthorized)
    }
}

/// `ReadState`: the hold once settled, whether Paused can be offered, and the active preset, for a
/// caller polkit allows [`READ_STATE_ACTION`] without a prompt. Without the daemon the hold is
/// read as it is.
///
/// # Errors
/// [`Error::NotAuthorized`]; a hold or a state file that is not root's alone.
pub async fn read_state<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
) -> Result<HelperState> {
    if !authority
        .authorizes(sender, &Details::none(READ_STATE_ACTION), false)
        .await?
    {
        return Err(Error::NotAuthorized);
    }
    let hold = {
        let _lock = keeping.locked().await;
        let daemon = reach.daemon().await;
        settled(reach, keeping, daemon.as_ref().map_err(Clone::clone)).await?
    };
    Ok(HelperState {
        can_pause: reach.can_schedule(),
        hold,
        active_preset: keeping.active_preset()?,
    })
}

/// What [`pause`] found: the daemon, its values, and the hold once settled.
struct Found<D> {
    daemon: D,
    values: Values,
    hold: Option<Hold>,
}

/// The checks of [`pause`], made before the prompt and again after it. Call with the lock held.
async fn pause_checks<R: Reach>(reach: &R, keeping: &Keeping) -> Result<Found<R::Daemon>> {
    if !reach.can_schedule() {
        return Err(Error::Refused(
            "there is no systemd to keep the deadline".to_owned(),
        ));
    }
    let daemon = reach.daemon().await?;
    let hold = settled(reach, keeping, Ok(&daemon)).await?;
    let values = values_of_daemon(&daemon).await?;
    let running = hold.as_ref().is_some_and(Hold::paused);
    if values.implicit == DeviceTarget::Allow && !running {
        return Err(Error::Refused(
            "unknown devices are let in already, and there is nothing to go back to".to_owned(),
        ));
    }
    let baseline = baseline_for_pause(hold.as_ref(), values);
    if values_of(&hold_for(baseline, None, false)).is_none() || values.inserted != baseline.inserted
    {
        return Err(Error::Refused(
            "leave Locked before Paused, or set a baseline that blocks unknown devices".to_owned(),
        ));
    }
    Ok(Found {
        daemon,
        values,
        hold,
    })
}

/// The values Paused goes back to: the running hold's baseline, or the daemon's values now.
fn baseline_for_pause(hold: Option<&Hold>, values: Values) -> Values {
    hold.filter(|h| h.paused() || h.screen_lock)
        .and_then(values_of)
        .unwrap_or(values)
}

/// `Pause`: starts Paused for `minutes` (one of [`PAUSE_CHOICES`]), or gives a running Paused a
/// new deadline, behind a prompt that says how long; returns the deadline in seconds since the
/// epoch. The hold is written and the timer scheduled before `ImplicitPolicyTarget=allow` is set;
/// when that fails the timer and the hold are put back as they were.
///
/// # Errors
/// [`Error::Refused`] for another length (before polkit), without systemd, without the daemon's
/// baseline to go back to; [`Error::NotAuthorized`] when polkit says no or the prompt is
/// dismissed; the daemon's and the timer's errors.
pub async fn pause<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    (sender, interactive): (&str, bool),
    minutes: u32,
) -> Result<u64> {
    let logout = u64::from(minutes) == PAUSE_UNTIL_LOGOUT;
    if !logout && !PAUSE_CHOICES.contains(&u64::from(minutes)) {
        return Err(Error::Refused(format!("unknown pause duration: {minutes}")));
    }
    let action = if logout {
        LOGOUT_PAUSE_ACTION
    } else {
        PAUSE_ACTION
    };
    if !authority.may(sender, action).await? {
        return Err(Error::NotAuthorized);
    }
    let session = if logout {
        Some(reach.logout_session(sender).await?)
    } else {
        None
    };
    {
        let _lock = keeping.locked().await;
        pause_checks(reach, keeping).await?;
    }
    let details = Details {
        action,
        pairs: if logout {
            Vec::new()
        } else {
            vec![("minutes", minutes.to_string())]
        },
    };
    if !authority.authorizes(sender, &details, interactive).await? {
        return Err(Error::NotAuthorized);
    }
    let _lock = keeping.locked().await;
    if let Some(session) = &session
        && reach.logout_session(sender).await? != *session
    {
        return Err(Error::Refused(
            "the desktop session changed during authentication".to_owned(),
        ));
    }
    let found = pause_checks(reach, keeping).await?;
    start_pause(reach, keeping, found, minutes, session).await
}

async fn arm<R: Reach>(reach: &R, hold: &Hold) -> Result<()> {
    if hold.logout_session.is_some() {
        reach.schedule_logout().await
    } else if let Some(until) = hold.paused_until {
        reach
            .schedule(until, until.saturating_sub(reach.now()).max(1))
            .await
    } else {
        Err(Error::Refused("a pause has no end condition".to_owned()))
    }
}

async fn start_pause<R: Reach>(
    reach: &R,
    keeping: &Keeping,
    found: Found<R::Daemon>,
    minutes: u32,
    session: Option<String>,
) -> Result<u64> {
    let baseline = baseline_for_pause(found.hold.as_ref(), found.values);
    // a Paused that runs or is not settled yet keeps its list: a device it let in is not taken for
    // one that was there before
    let present = match &found.hold {
        Some(hold) if hold.paused() || hold.ended.is_some() => hold.present.clone(),
        _ => found
            .daemon
            .list_devices(&Rule::new(Target::Match))
            .await?
            .iter()
            .map(|device| device.handle.0)
            .collect(),
    };
    let until = session
        .is_none()
        .then(|| reach.now() + u64::from(minutes) * 60);
    let hold = Hold {
        present,
        logout_session: session,
        ..hold_for(baseline, until, false)
    };
    keeping.store(Some(&hold))?;
    let changed = match arm(reach, &hold).await {
        Ok(()) if !logout_still_open(reach, &hold).await => Err(Error::Refused(
            "the desktop session ended before the pause started".to_owned(),
        )),
        Ok(()) if found.values.implicit == DeviceTarget::Allow => Ok(()),
        Ok(()) => {
            let allow = Parameter::ImplicitPolicyTarget(DeviceTarget::Allow);
            match found.daemon.set_parameter(allow).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    if let Err(timer) = reach.unschedule().await {
                        log::warn!("the timer of a Paused that did not start stays: {timer}");
                    }
                    Err(error)
                }
            }
        }
        Err(error) => Err(error),
    };
    if let Err(error) = changed {
        keeping.store(found.hold.as_ref())?;
        if let Some(old) = found.hold.filter(Hold::paused) {
            if let Err(timer) = arm(reach, &old).await {
                // a Paused with no timer would last until someone looks: it ends now instead
                log::warn!("the timer of the running Paused is not put back, so it ends: {timer}");
                if let Err(end_error) = end(reach, keeping, Ok(&found.daemon), old).await {
                    log::warn!("the running Paused could not be ended: {end_error}");
                }
            }
        } else if let Err(timer) = reach.unschedule().await {
            log::warn!("the timer of a Paused that did not start stays: {timer}");
        }
        return Err(error);
    }
    Ok(until.unwrap_or_default())
}

async fn logout_still_open<R: Reach>(reach: &R, hold: &Hold) -> bool {
    match &hold.logout_session {
        Some(session) => reach.session_alive(session).await,
        None => true,
    }
}

/// Checks the current hold under the same lock used to start or replace it.
pub(super) async fn check_paused<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
    logout: bool,
) -> Result<()> {
    allowed(authority, sender).await?;
    let _lock = keeping.locked().await;
    let Some(hold) = keeping.load()?.filter(Hold::paused) else {
        return Ok(());
    };
    // A queued callback must leave a different kind of pause alone.
    if hold.logout_session.is_some() != logout
        || (logout && !hold.end_failed && logout_still_open(reach, &hold).await)
    {
        return Ok(());
    }
    end_locked(reach, keeping).await.map(|_| ())
}

/// `EndPaused`: ends a running Paused now, for a caller polkit allows [`super::ACTION`]. With no
/// Paused hold it succeeds and changes nothing.
///
/// # Errors
/// [`Error::NotAuthorized`]; the daemon's errors (the hold then notes `end-failed`).
pub async fn end_paused<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
) -> Result<()> {
    allowed(authority, sender).await?;
    let _lock = keeping.locked().await;
    end_locked(reach, keeping).await.map(|_| ())
}

/// Ends a running Paused, with the lock held; the hold after.
async fn end_locked<R: Reach>(reach: &R, keeping: &Keeping) -> Result<Option<Hold>> {
    let daemon = reach.daemon().await;
    let hold = settled(reach, keeping, daemon.as_ref().map_err(Clone::clone)).await;
    match hold {
        Ok(Some(hold)) if hold.paused() => {
            end(reach, keeping, daemon.as_ref().map_err(Clone::clone), hold)
                .await
                .map(Some)
        }
        // without the daemon a Paused cannot be judged: it is ended, which fails and is noted
        Err(error) => match keeping.load()? {
            Some(hold) if hold.paused() => end(reach, keeping, Err(error), hold).await.map(Some),
            _ => Err(error),
        },
        Ok(hold) => Ok(hold),
    }
}

/// `SetParameter` on `ImplicitPolicyTarget`: [`super::protect`] with the hold's lock held, so it
/// never runs between a `Pause`'s writes; then [`implicit_set`].
///
/// # Errors
/// As [`super::protect`].
pub async fn set_implicit<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
    change: Parameter,
) -> Result<Parameter> {
    let _lock = keeping.locked().await;
    let set = super::protect(reach, authority, sender, change).await;
    if set.is_ok() {
        implicit_set(reach, keeping).await;
    }
    set
}

/// After `SetParameter` on `ImplicitPolicyTarget`, with the lock held: a running Paused hold whose
/// daemon no longer lets unknown devices in ends, as [`end_paused`] ends one. It is judged by the
/// daemon's values as they are now, not by the value asked for.
pub(super) async fn implicit_set<R: Reach>(reach: &R, keeping: &Keeping) {
    let noted = match keeping.load() {
        Ok(Some(hold)) if hold.paused() => match reach.daemon().await {
            Ok(daemon) => match values_of_daemon(&daemon).await {
                Ok(values) if values.implicit != DeviceTarget::Allow => {
                    let ended = Hold {
                        paused_until: None,
                        logout_session: None,
                        ended: Some(reach.now()),
                        end_failed: false,
                        ..hold
                    };
                    match keeping.store(Some(&ended)) {
                        Ok(()) => reach.unschedule().await,
                        Err(error) => Err(error),
                    }
                }
                Ok(_) => Ok(()),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        Ok(_) => Ok(()),
        Err(error) => Err(error),
    };
    if let Err(error) = noted {
        log::warn!("the end of Paused by SetParameter is not noted: {error}");
    }
}

/// `LockForScreen`: Locked while the screen is locked. A running Paused is ended first; then
/// `InsertedDevicePolicy=block`, noted in the hold as the screen lock's with the baseline. A Locked
/// that is on already is left as it is.
///
/// # Errors
/// [`Error::NotAuthorized`]; the daemon's errors.
pub async fn lock_for_screen<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
) -> Result<()> {
    allowed(authority, sender).await?;
    let _lock = keeping.locked().await;
    let hold = end_locked(reach, keeping).await?;
    if hold.as_ref().is_some_and(|h| h.screen_lock) {
        return Ok(());
    }
    let daemon = reach.daemon().await?;
    let values = values_of_daemon(&daemon).await?;
    if values.inserted == InsertedDevicePolicy::Block {
        return Ok(());
    }
    let made = hold_for(values, None, true);
    let new = values_of(&made).map(|_| Hold {
        present: hold.as_ref().map_or_default(|h| h.present.clone()),
        ended: hold.as_ref().and_then(|h| h.ended),
        end_failed: hold.as_ref().is_some_and(|h| h.end_failed),
        ..made
    });
    // a baseline that lets unknown devices in has nothing to go back to: Locked stays at unlock
    if let Some(new) = &new {
        keeping.store(Some(new))?;
    }
    let lock = Parameter::InsertedDevicePolicy(InsertedDevicePolicy::Block);
    if let Err(error) = daemon.set_parameter(lock).await {
        if new.is_some() {
            keeping.store(hold.as_ref())?;
        }
        return Err(error);
    }
    Ok(())
}

/// `UnlockForScreen`: when the hold is the screen lock's, `InsertedDevicePolicy` goes back to the
/// baseline, where that is protective and no looser than configured; the hold forgets the lock.
///
/// # Errors
/// [`Error::NotAuthorized`]; the daemon's errors.
pub async fn unlock_for_screen<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
) -> Result<()> {
    allowed(authority, sender).await?;
    let _lock = keeping.locked().await;
    let daemon = reach.daemon().await?;
    let Some(hold) = settled(reach, keeping, Ok(&daemon)).await? else {
        return Ok(());
    };
    if !hold.screen_lock {
        return Ok(());
    }
    let baseline =
        values_of(&hold).ok_or_else(|| Error::Refused("the hold names no values".to_owned()))?;
    let change = Parameter::InsertedDevicePolicy(baseline.inserted);
    if permitted(change, baseline.implicit, reach.configured()) {
        daemon.set_parameter(change).await?;
    }
    let left = Hold {
        screen_lock: false,
        ..hold
    };
    keeping.store((left.ended.is_some()).then_some(&left))
}

/// `Settle`: forgets an ended hold (`ended`, `present`, `end-failed`). Never touches a Paused
/// that runs.
///
/// # Errors
/// [`Error::NotAuthorized`]; the daemon's errors.
pub async fn settle<R: Reach, A: Authority>(
    reach: &R,
    authority: &A,
    keeping: &Keeping,
    sender: &str,
) -> Result<()> {
    allowed(authority, sender).await?;
    let _lock = keeping.locked().await;
    let daemon = reach.daemon().await?;
    match settled(reach, keeping, Ok(&daemon)).await? {
        Some(hold) if hold.ended.is_some() && !hold.paused() => {
            let left = Hold {
                ended: None,
                present: Vec::new(),
                end_failed: false,
                ..hold
            };
            keeping.store(left.screen_lock.then_some(&left))
        }
        _ => Ok(()),
    }
}

/// `SetActivePreset`: makes the saved preset `id` the active one, for a caller polkit allows
/// [`super::ACTION`], only when its enabled rules are the live policy's.
///
/// # Errors
/// [`Error::Refused`] for an id no preset has (before polkit), a preset that is missing, damaged
/// or not the live policy; [`Error::NotAuthorized`]; the daemon's errors.
pub async fn set_active_preset<R: Reach, A: Authority>(
    reach: &R,
    store: &PresetStore,
    authority: &A,
    keeping: &Keeping,
    (sender, id): (&str, &str),
) -> Result<()> {
    super::presets::checked_id(id, false)?;
    allowed(authority, sender).await?;
    let entry = store.get(id).map_err(Error::from)?;
    let preset = entry
        .preset
        .map_err(|_| Error::Refused(format!("the preset {id} is damaged")))?;
    let daemon = reach.daemon().await?;
    let live = daemon.list_rule_lines(None).await?;
    if !equals(&preset, &live) {
        return Err(Error::Refused(format!(
            "the preset {id} is not the live policy"
        )));
    }
    keeping.set_active(Some(id))
}
