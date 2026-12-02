//! The helper's calls, counted, and when it may exit for having had none.
//!
//! The helper owns its bus name until it dies, and the bus does not start a second one while the
//! name has an owner: a call delivered between "nothing is running" and the exit would never be
//! answered. So [`Idle`] has the helper give up the name first ([`Step::Release`]) and look
//! again: a call the bus delivered before the release is served to its end, and one made after it
//! starts a new helper. The helper never asks for the name back, since systemd stops a
//! `Type=dbus` service that has released its name.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// The helper's calls: how many are running, and how often one started or ended.
#[derive(Debug, Default)]
pub struct Calls {
    busy: AtomicUsize,
    changes: AtomicU64,
}

impl Calls {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            busy: AtomicUsize::new(0),
            changes: AtomicU64::new(0),
        }
    }

    /// A call is `starting`, or one ended: what [`super::Service`] reports.
    pub fn note(&self, starting: bool) {
        if starting {
            self.busy.fetch_add(1, Ordering::SeqCst);
        } else {
            self.busy.fetch_sub(1, Ordering::SeqCst);
        }
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    /// The calls running now.
    #[must_use]
    pub fn busy(&self) -> usize {
        self.busy.load(Ordering::SeqCst)
    }

    fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }
}

/// One call, reported as started when made and as ended when dropped: also when the call's future
/// is dropped half-way or panics.
pub(super) struct Busy<'a>(&'a (dyn Fn(bool) + Send + Sync));

impl<'a> Busy<'a> {
    pub(super) fn new(activity: &'a (dyn Fn(bool) + Send + Sync)) -> Self {
        activity(true);
        Self(activity)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        (self.0)(false);
    }
}

/// What the helper does after a look at its calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Keep serving and look again later.
    Wait,
    /// Give up the bus name, keep serving, and look again once the calls the bus had already
    /// delivered have had time to start.
    Release,
    /// Exit: the name is released and no call is running or started since.
    Exit,
}

/// Decides when the helper exits: after `limit` with no call, and never with a call unanswered.
#[derive(Debug)]
pub struct Idle {
    limit: Duration,
    /// When a call was last seen running, starting or ending.
    since: Duration,
    /// [`Calls::changes`] at the last look.
    seen: u64,
    released: bool,
}

impl Idle {
    /// For a helper that started at `now` (any clock that only goes forward).
    #[must_use]
    pub const fn new(limit: Duration, now: Duration) -> Self {
        Self {
            limit,
            since: now,
            seen: 0,
            released: false,
        }
    }

    /// Looks at `calls` at `now`. Once it has answered [`Step::Release`] it only waits for the
    /// calls to end: a look that finds a call running, or one that started or ended since the look
    /// before, is [`Step::Wait`], and the next quiet look is [`Step::Exit`].
    pub fn step(&mut self, calls: &Calls, now: Duration) -> Step {
        let changes = calls.changes();
        if calls.busy() > 0 || changes != self.seen {
            self.seen = changes;
            self.since = now;
            return Step::Wait;
        }
        if self.released {
            return Step::Exit;
        }
        if now.saturating_sub(self.since) < self.limit {
            return Step::Wait;
        }
        self.released = true;
        Step::Release
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures_executor::block_on;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(60);

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_call_dropped_half_way_is_no_longer_counted() {
        let calls = Arc::new(Calls::new());
        let counted = Arc::clone(&calls);
        let activity: Box<dyn Fn(bool) + Send + Sync> = Box::new(move |on| counted.note(on));
        let mut call = Box::pin(async {
            let _busy = Busy::new(&*activity);
            std::future::pending::<()>().await;
        });
        block_on(async { assert!(futures_util::poll!(&mut call).is_pending()) });
        assert_eq!(calls.busy(), 1);
        drop(call);
        assert_eq!(calls.busy(), 0);
    }

    #[test]
    fn a_call_that_panics_is_no_longer_counted() {
        let calls = Arc::new(Calls::new());
        let counted = Arc::clone(&calls);
        let panicked = std::panic::catch_unwind(move || {
            let activity = move |on| counted.note(on);
            let _busy = Busy::new(&activity);
            panic!("the call panics");
        });
        assert!(panicked.is_err());
        assert_eq!(calls.busy(), 0);
    }

    #[test]
    fn the_helper_exits_a_minute_after_its_last_call() {
        let calls = Calls::new();
        let mut idle = Idle::new(LIMIT, at(0));
        calls.note(true);
        assert_eq!(idle.step(&calls, at(5)), Step::Wait);
        assert_eq!(idle.step(&calls, at(100)), Step::Wait, "a call is running");
        calls.note(false);
        assert_eq!(idle.step(&calls, at(105)), Step::Wait);
        assert_eq!(idle.step(&calls, at(160)), Step::Wait);
        assert_eq!(idle.step(&calls, at(165)), Step::Release);
        assert_eq!(idle.step(&calls, at(166)), Step::Exit);
    }

    #[test]
    fn a_helper_nobody_calls_exits_after_a_minute() {
        let calls = Calls::new();
        let mut idle = Idle::new(LIMIT, at(0));
        assert_eq!(idle.step(&calls, at(55)), Step::Wait);
        assert_eq!(idle.step(&calls, at(60)), Step::Release);
        assert_eq!(idle.step(&calls, at(61)), Step::Exit);
    }

    #[test]
    fn a_call_delivered_while_the_name_is_released_is_served_before_the_exit() {
        let calls = Calls::new();
        let mut idle = Idle::new(LIMIT, at(0));
        assert_eq!(idle.step(&calls, at(60)), Step::Release);
        calls.note(true);
        assert_eq!(idle.step(&calls, at(61)), Step::Wait);
        assert_eq!(idle.step(&calls, at(62)), Step::Wait, "still running");
        calls.note(false);
        assert_eq!(idle.step(&calls, at(63)), Step::Wait, "it ended since");
        assert_eq!(idle.step(&calls, at(64)), Step::Exit);
    }

    #[test]
    fn a_call_that_came_and_went_between_two_looks_still_holds_the_exit_back() {
        let calls = Calls::new();
        let mut idle = Idle::new(LIMIT, at(0));
        assert_eq!(idle.step(&calls, at(60)), Step::Release);
        calls.note(true);
        calls.note(false);
        assert_eq!(idle.step(&calls, at(61)), Step::Wait);
        calls.note(true);
        calls.note(false);
        assert_eq!(idle.step(&calls, at(62)), Step::Wait);
        assert_eq!(idle.step(&calls, at(63)), Step::Exit);
    }

    #[test]
    fn a_released_name_is_not_released_twice() {
        let calls = Calls::new();
        let mut idle = Idle::new(LIMIT, at(0));
        assert_eq!(idle.step(&calls, at(60)), Step::Release);
        calls.note(true);
        assert_eq!(idle.step(&calls, at(61)), Step::Wait);
        calls.note(false);
        assert_eq!(idle.step(&calls, at(200)), Step::Wait);
        assert_eq!(idle.step(&calls, at(201)), Step::Exit);
    }
}
