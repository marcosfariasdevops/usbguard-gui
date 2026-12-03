//! What the Helper keeps (ADR 0025): the Paused hold and the active preset, as a frontend reads them
//! with `ReadState` and changes them with `Pause`, `EndPaused`, `LockForScreen`,
//! `UnlockForScreen`, `Settle` and `SetActivePreset`. The Helper says only that something changed,
//! with the signal `StateChanged` ([`state_changes`]); the frontend then reads the state again.
//!
//! The state goes over the bus as a dictionary ([`to_wire`], [`from_wire`]), so a later key is not a
//! new signature.

use std::collections::HashMap;

use futures_util::StreamExt;
use zbus::proxy::MethodFlags;
use zbus::{Connection, MatchRule, MessageStream, OwnedVariant, Variant};

use super::{BUS_NAME, INTERFACE, OBJECT_PATH};
use crate::daemon::{Error, Result, call_on};
use crate::protection::Hold;

/// The signal that says the hold or the active preset changed.
pub const STATE_CHANGED: &str = "StateChanged";

/// What `ReadState` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelperState {
    /// Whether the Helper can keep a deadline (systemd runs), so Paused can be offered.
    pub can_pause: bool,
    /// The hold, when there is one.
    pub hold: Option<Hold>,
    /// The id of the active preset, a saved preset's.
    pub active_preset: Option<String>,
}

impl HelperState {
    /// When Paused ends, in seconds since the epoch, while one runs.
    #[must_use]
    pub fn paused_until(&self) -> Option<u64> {
        self.hold.as_ref().and_then(|hold| hold.paused_until)
    }
}

/// The dictionary `ReadState` answers with: `can-pause` always, the hold's keys while there is one
/// (`baseline-inserted` and `baseline-implicit` with it, `paused-until` while Paused, `screen-lock`
/// when set, `present`, `ended` while not settled, `end-failed` when set) and `active-preset`
/// when there is one.
#[must_use]
pub fn to_wire(state: &HelperState) -> HashMap<String, OwnedVariant> {
    let mut map = HashMap::new();
    map.insert("can-pause".to_owned(), OwnedVariant::from(state.can_pause));
    let mut text = |key: &str, value: &str| {
        // why: a string always converts; the error is for a file descriptor
        if let Ok(value) = OwnedVariant::try_from(Variant::from(value)) {
            map.insert(key.to_owned(), value);
        }
    };
    if let Some(hold) = &state.hold {
        text("baseline-inserted", &hold.inserted);
        text("baseline-implicit", &hold.implicit);
    }
    if let Some(id) = &state.active_preset {
        text("active-preset", id);
    }
    if let Some(hold) = &state.hold {
        if let Some(until) = hold.paused_until {
            map.insert("paused-until".to_owned(), OwnedVariant::from(until));
        }
        if hold.screen_lock {
            map.insert("screen-lock".to_owned(), OwnedVariant::from(true));
        }
        if let Ok(present) = OwnedVariant::try_from(Variant::from(hold.present.clone())) {
            map.insert("present".to_owned(), present);
        }
        if let Some(ended) = hold.ended {
            map.insert("ended".to_owned(), OwnedVariant::from(ended));
        }
        if hold.end_failed {
            map.insert("end-failed".to_owned(), OwnedVariant::from(true));
        }
    }
    map
}

/// The state in a `ReadState` answer. A key that is missing, or of another type, counts as not
/// set; a hold needs both baseline keys.
#[must_use]
pub fn from_wire<S: std::hash::BuildHasher>(map: &HashMap<String, OwnedVariant, S>) -> HelperState {
    fn get<T: TryFrom<OwnedVariant>, S: std::hash::BuildHasher>(
        map: &HashMap<String, OwnedVariant, S>,
        key: &str,
    ) -> Option<T> {
        map.get(key)
            .and_then(|value| T::try_from(value.clone()).ok())
    }
    let hold = match (
        get::<String, S>(map, "baseline-inserted"),
        get::<String, S>(map, "baseline-implicit"),
    ) {
        (Some(inserted), Some(implicit)) => Some(Hold {
            inserted,
            implicit,
            paused_until: get(map, "paused-until"),
            screen_lock: get(map, "screen-lock").unwrap_or(false),
            present: get(map, "present").unwrap_or_default(),
            ended: get(map, "ended"),
            end_failed: get(map, "end-failed").unwrap_or(false),
        }),
        _ => None,
    };
    HelperState {
        can_pause: get(map, "can-pause").unwrap_or(false),
        hold,
        active_preset: get(map, "active-preset"),
    }
}

/// Asks the Helper on `conn` for its state, starting it if needed. Never prompts.
///
/// # Errors
/// [`Error::NotAuthorized`] when polkit does not allow this session; [`Error::NotRunning`] when
/// the Helper is not installed; [`Error::Incompatible`] for a Helper without the method.
pub async fn read_state(conn: &Connection) -> Result<HelperState> {
    let map: HashMap<String, OwnedVariant> = call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "ReadState",
        MethodFlags::empty(),
        &(),
    )
    .await?;
    Ok(from_wire(&map))
}

/// Asks the Helper on `conn` to start Paused for `minutes` (5, 15 or 60), or to give a running one
/// a new deadline, behind a password prompt; returns the deadline in seconds since the epoch. The
/// call allows interactive authorization: the prompt waits for the user.
///
/// # Errors
/// [`Error::Refused`] for another length, without systemd, or when the daemon's baseline lets
/// unknown devices in already; [`Error::NotAuthorized`] when the prompt was dismissed or refused;
/// [`Error::NotRunning`] when the Helper or the daemon is not there.
pub async fn pause_through(conn: &Connection, minutes: u64) -> Result<u64> {
    let minutes = u32::try_from(minutes).map_err(|_| Error::Refused("too long".to_owned()))?;
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "Pause",
        MethodFlags::ALLOW_INTERACTIVE_AUTH,
        &(minutes,),
    )
    .await
}

/// A method of the Helper's that takes nothing and answers nothing, without a prompt.
async fn call_plain(conn: &Connection, method: &str) -> Result<()> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        method,
        MethodFlags::empty(),
        &(),
    )
    .await
}

/// Asks the Helper on `conn` to end Paused now. Never prompts; with no Paused it changes nothing.
///
/// # Errors
/// [`Error::NotAuthorized`], [`Error::NotRunning`], the daemon's own errors.
pub async fn end_paused_through(conn: &Connection) -> Result<()> {
    call_plain(conn, "EndPaused").await
}

/// Asks the Helper on `conn` for Locked while the screen is locked. Never prompts.
///
/// # Errors
/// As [`end_paused_through`].
pub async fn lock_for_screen_through(conn: &Connection) -> Result<()> {
    call_plain(conn, "LockForScreen").await
}

/// Asks the Helper on `conn` to leave the Locked of [`lock_for_screen_through`]. Never prompts.
///
/// # Errors
/// As [`end_paused_through`].
pub async fn unlock_for_screen_through(conn: &Connection) -> Result<()> {
    call_plain(conn, "UnlockForScreen").await
}

/// Asks the Helper on `conn` to forget an ended hold (`ended` and `present`). Never prompts.
///
/// # Errors
/// As [`end_paused_through`].
pub async fn settle_through(conn: &Connection) -> Result<()> {
    call_plain(conn, "Settle").await
}

/// Asks the Helper on `conn` to make the saved preset `id` the active one; it does only when the
/// preset's enabled rules are the live policy. Never prompts.
///
/// # Errors
/// [`Error::Refused`] for a preset that is not saved or does not equal the live policy; as
/// [`end_paused_through`].
pub async fn set_active_preset_through(conn: &Connection, id: &str) -> Result<()> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "SetActivePreset",
        MethodFlags::empty(),
        &(id,),
    )
    .await
}

/// The Helper's `StateChanged` signals on `conn`, one item each. Does not start the Helper.
///
/// # Errors
/// The bus's own errors when the match cannot be added.
pub async fn state_changes(
    conn: &Connection,
) -> Result<impl futures_util::Stream<Item = ()> + use<>> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BUS_NAME)
        .interface(INTERFACE)
        .member(STATE_CHANGED)
        .path(OBJECT_PATH)
        .build()
        .map_err(|e| Error::Other(e.to_string()))?;
    let stream = MessageStream::for_match_rule(rule, conn, None)
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    Ok(stream.filter_map(|message| std::future::ready(message.ok().map(|_| ()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_goes_over_the_wire_and_back() {
        let state = HelperState {
            can_pause: true,
            hold: Some(Hold {
                inserted: "apply-policy".to_owned(),
                implicit: "block".to_owned(),
                paused_until: Some(1_800_000_000),
                screen_lock: true,
                present: vec![1, 4],
                ended: Some(1_799_999_000),
                end_failed: true,
            }),
            active_preset: Some("home".to_owned()),
        };
        assert_eq!(from_wire(&to_wire(&state)), state);
        let empty = HelperState::default();
        assert_eq!(from_wire(&to_wire(&empty)), empty);
    }

    #[test]
    fn a_hold_needs_its_baseline_and_a_key_of_another_type_is_not_set() {
        let mut map = to_wire(&HelperState::default());
        map.insert("paused-until".to_owned(), OwnedVariant::from(5_u64));
        map.insert("can-pause".to_owned(), OwnedVariant::from(7_u32));
        assert_eq!(from_wire(&map), HelperState::default());
    }
}
