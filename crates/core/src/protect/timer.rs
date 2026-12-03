//! The deadline of Paused, kept by systemd (ADR 0025): a transient timer,
//! [`TIMER_UNIT`], that starts the shipped oneshot [`END_UNIT`] at the deadline. It has two
//! triggers: `OnCalendar=` at the deadline, a wall-clock time systemd acts on at resume when it
//! passed during sleep, and `OnActiveSec=` of the length, which fires first when the clock is set
//! back. A new deadline replaces the timer.

use std::path::Path;
use std::time::Duration;

use zbus::proxy::MethodFlags;
use zbus::{Connection, Variant};

use crate::daemon::{Error, Result, call_on};

/// The transient timer, a fixed name.
pub const TIMER_UNIT: &str = "usbguard-gui-end-paused.timer";
/// The unit it starts, which the Helper's package ships.
pub const END_UNIT: &str = "usbguard-gui-end-paused.service";

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// How often a timer that is still being taken down is waited for before the new one is started.
const TRIES: u32 = 20;
const WAIT: Duration = Duration::from_millis(50);

/// Whether systemd is the service manager (`sd_booted`): only then is there a timer to keep the
/// deadline.
#[must_use]
pub fn booted() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// `seconds` since the epoch as a calendar time in UTC, `YYYY-MM-DD HH:MM:SS UTC`, as
/// `OnCalendar=` reads it.
#[must_use]
pub fn calendar(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (year, month, day) = civil(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The date `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The timer's properties for a deadline `deadline` (seconds since the epoch) that is `length`
/// seconds away. Only the deadline varies. The names are the ones systemd's `StartTransientUnit`
/// takes for a timer (`src/core/dbus-timer.c`): `TimersMonotonic` and `TimersCalendar` with the
/// unit file's base names (`OnActiveSec`, its value in microseconds, and `OnCalendar`). A timer
/// has no `Unit` to set: it starts the service of its own name, [`END_UNIT`].
#[must_use]
pub fn properties(deadline: u64, length: u64) -> Vec<(&'static str, Variant<'static>)> {
    vec![
        (
            "Description",
            Variant::from("USBGuard GUI: end Paused at its deadline"),
        ),
        (
            "TimersCalendar",
            Variant::from(vec![("OnCalendar".to_owned(), calendar(deadline))]),
        ),
        (
            "TimersMonotonic",
            Variant::from(vec![(
                "OnActiveSec".to_owned(),
                length.saturating_mul(1_000_000),
            )]),
        ),
        // the default accuracy is a minute
        ("AccuracyUSec", Variant::from(1_000_000_u64)),
        // gone once it fired, so the next Paused can make it again
        ("RemainAfterElapse", Variant::from(false)),
    ]
}

/// systemd's manager on the system bus.
#[derive(Clone, Debug)]
pub struct Systemd {
    conn: Connection,
}

impl Systemd {
    #[must_use]
    pub const fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// Stops the timer; one that is not there is fine.
    ///
    /// # Errors
    /// systemd's errors.
    pub async fn unschedule(&self) -> Result<()> {
        let stopped: Result<zbus::OwnedObjectPath> = call_on(
            &self.conn,
            SYSTEMD,
            SYSTEMD_PATH,
            MANAGER,
            "StopUnit",
            MethodFlags::empty(),
            &(TIMER_UNIT, "replace"),
        )
        .await;
        match stopped {
            Ok(_) => Ok(()),
            Err(error) if error.to_string().contains("not loaded") => Ok(()),
            Err(error) if error.to_string().contains("NoSuchUnit") => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Replaces the timer with one for `deadline`, `length` seconds away.
    ///
    /// # Errors
    /// systemd's errors.
    pub async fn schedule(&self, deadline: u64, length: u64) -> Result<()> {
        self.unschedule().await?;
        let aux: Vec<(&str, Vec<(&str, Variant<'_>)>)> = Vec::new();
        let mut tries = 0;
        loop {
            let started: Result<zbus::OwnedObjectPath> = call_on(
                &self.conn,
                SYSTEMD,
                SYSTEMD_PATH,
                MANAGER,
                "StartTransientUnit",
                MethodFlags::empty(),
                &(TIMER_UNIT, "replace", properties(deadline, length), &aux),
            )
            .await;
            match started {
                Ok(_) => return Ok(()),
                // the stopped timer is unloaded a moment after the stop job ends
                Err(error) if tries < TRIES && error.to_string().contains("exists") => {
                    tries += 1;
                    std::thread::sleep(WAIT);
                }
                Err(error) => return Err(Error::Other(format!("{TIMER_UNIT}: {error}"))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deadline_is_a_calendar_time_in_utc() {
        assert_eq!(calendar(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(calendar(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(calendar(1_800_000_000), "2027-01-15 08:00:00 UTC");
        assert_eq!(calendar(4_102_444_799), "2099-12-31 23:59:59 UTC");
    }

    #[test]
    fn the_timer_fires_at_the_deadline_or_after_the_length_whichever_comes_first() {
        let props = properties(1_800_000_000, 900);
        let get = |name: &str| {
            props
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        assert!(
            props.iter().all(|(n, _)| *n != "Unit"),
            "a timer's Unit is not settable"
        );
        assert_eq!(
            TIMER_UNIT.strip_suffix(".timer"),
            END_UNIT.strip_suffix(".service"),
            "the timer starts the service of its own name"
        );
        assert_eq!(
            get("TimersCalendar"),
            Variant::from(vec![(
                "OnCalendar".to_owned(),
                "2027-01-15 08:00:00 UTC".to_owned()
            )])
        );
        assert_eq!(
            get("TimersMonotonic"),
            Variant::from(vec![("OnActiveSec".to_owned(), 900_000_000_u64)])
        );
        assert_eq!(get("RemainAfterElapse"), Variant::from(false));
    }
}
