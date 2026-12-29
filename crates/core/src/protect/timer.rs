//! The deadline of Paused, kept by systemd (ADR 0025): a transient timer,
//! [`TIMER_UNIT`], that starts the shipped oneshot [`END_UNIT`] at the deadline. It has two
//! triggers: `OnCalendar=` at the deadline, a wall-clock time systemd acts on at resume when it
//! passed during sleep, and `OnActiveSec=` of the length, which fires first when the clock is set
//! back. A new deadline replaces the timer.

use std::path::Path;

use zbus::{Connection, Variant};

use super::proxy::ManagerProxy;
use crate::daemon::{Error, Result, wire};

/// The transient timer, a fixed name.
pub const TIMER_UNIT: &str = "usbguard-gui-end-paused.timer";
/// The unit it starts, which the Helper's package ships.
pub const END_UNIT: &str = "usbguard-gui-end-paused.service";

/// How often systemd is asked whether a stopped timer is unloaded yet, at most.
const LOOKS: u32 = 1000;
/// How often a timer made again meanwhile is stopped before the new one is given up.
const TRIES: u32 = 3;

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

    /// systemd's manager.
    async fn manager(&self) -> Result<ManagerProxy<'static>> {
        wire(ManagerProxy::new(&self.conn).await)
    }

    /// Whether systemd has the timer loaded.
    async fn loaded(&self) -> Result<bool> {
        match wire(self.manager().await?.get_unit(TIMER_UNIT).await) {
            Ok(_) => Ok(true),
            Err(error) if is_systemd_error(&error, "NoSuchUnit") => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Stops the timer and waits until systemd has unloaded it, so a new one of the same name can be
    /// made; one that is not there is fine. Each look is a call to systemd, so the wait never
    /// blocks the thread.
    ///
    /// # Errors
    /// systemd's errors; [`Error::Other`] when the timer stays loaded.
    pub async fn unschedule(&self) -> Result<()> {
        let manager = self.manager().await?;
        match wire(manager.stop_unit(TIMER_UNIT, "replace").await) {
            Ok(_) => {}
            Err(error) if is_systemd_error(&error, "NoSuchUnit") => return Ok(()),
            Err(error) => return Err(error),
        }
        for look in 0..LOOKS {
            if !self.loaded().await? {
                return Ok(());
            }
            if look == LOOKS / 2 {
                // a unit that failed stays loaded until its failure is reset
                let reset = wire(manager.reset_failed_unit(TIMER_UNIT).await);
                if let Err(error) = reset {
                    log::warn!("{TIMER_UNIT}: {error}");
                }
            }
        }
        Err(Error::Other(format!(
            "{TIMER_UNIT} stays loaded after it stopped"
        )))
    }

    /// Replaces the timer with one for `deadline`, `length` seconds away.
    ///
    /// # Errors
    /// systemd's errors.
    pub async fn schedule(&self, deadline: u64, length: u64) -> Result<()> {
        self.start(&properties(deadline, length)).await
    }

    /// Polls logind from the system service even after both desktop frontends have quit.
    ///
    /// # Errors
    /// Returns systemd's error if the timer could not be armed.
    pub async fn schedule_logout(&self) -> Result<()> {
        self.start(&[
            (
                "Description",
                // i18n: not shown, the system timer description is used in systemd diagnostics.
                Variant::from("USBGuard GUI: check for logout"),
            ),
            ("Unit", Variant::from("usbguard-gui-check-logout.service")),
            (
                "TimersMonotonic",
                Variant::from(vec![
                    ("OnActiveSec".to_owned(), 2_000_000_u64),
                    ("OnUnitInactiveSec".to_owned(), 2_000_000_u64),
                ]),
            ),
            ("AccuracyUSec", Variant::from(100_000_u64)),
        ])
        .await?;
        let manager = self.manager().await?;
        let path = wire(manager.get_unit(TIMER_UNIT).await)?;
        let unit: zbus::Proxy<'_> = wire(
            zbus::proxy::Builder::new(&self.conn)
                .destination("org.freedesktop.systemd1")
                .path(path.as_str())
                .interface("org.freedesktop.systemd1.Unit")
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await,
        )?;
        for _ in 0..LOOKS {
            let state: String = wire(unit.get_property("ActiveState").await)?;
            match state.as_str() {
                "active" => return Ok(()),
                "failed" => break,
                _ => {}
            }
        }
        Err(Error::Other(
            "the logout timer did not become active".to_owned(),
        ))
    }

    async fn start(&self, properties: &[(&str, Variant<'_>)]) -> Result<()> {
        let aux: Vec<(&str, Vec<(&str, Variant<'_>)>)> = Vec::new();
        let mut tries = 0;
        loop {
            self.unschedule().await?;
            let started = wire(
                self.manager()
                    .await?
                    .start_transient_unit(TIMER_UNIT, "replace", properties, &aux)
                    .await,
            );
            match started {
                Ok(_) => return Ok(()),
                // made again meanwhile: stop it and wait once more
                Err(error) if tries < TRIES && is_systemd_error(&error, "UnitExists") => tries += 1,
                Err(error) => return Err(Error::Other(format!("{TIMER_UNIT}: {error}"))),
            }
        }
    }
}

/// Whether `error` is systemd's D-Bus error `org.freedesktop.systemd1.<name>`.
fn is_systemd_error(error: &Error, name: &str) -> bool {
    matches!(error, Error::Other(text) if text
        .strip_prefix("org.freedesktop.systemd1.")
        .and_then(|rest| rest.strip_prefix(name))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemds_errors_are_told_by_their_name() {
        let exists = Error::Other(
            "org.freedesktop.systemd1.UnitExists: Unit usbguard-gui-end-paused.timer was already loaded"
                .to_owned(),
        );
        assert!(is_systemd_error(&exists, "UnitExists"));
        assert!(!is_systemd_error(&exists, "NoSuchUnit"));
        let none = Error::Other("org.freedesktop.systemd1.NoSuchUnit".to_owned());
        assert!(is_systemd_error(&none, "NoSuchUnit"));
        assert!(!is_systemd_error(&none, "NoSuch"));
        assert!(!is_systemd_error(
            &Error::Refused("UnitExists".to_owned()),
            "UnitExists"
        ));
    }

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
