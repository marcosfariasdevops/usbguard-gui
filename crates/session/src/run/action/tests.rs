//! What becomes of an action that waits, on its own: the wait and the clock are the test's.

use super::*;

const WAIT: Duration = Duration::from_secs(30);

/// Nothing asked for yet, and the connection has said `state`.
fn asked(state: &State) -> Asked {
    let mut asked = Asked::new(None, WAIT);
    asked.connection(state);
    asked
}

fn connected() -> State {
    State::Connected {
        devices: Vec::new(),
    }
}

#[test]
fn an_action_waits_for_the_state_and_is_done_when_it_is_known() {
    let start = Instant::now();
    let mut asked = asked(&connected());
    asked.ask(Action::Lock, start);
    assert_eq!(asked.due(), Some(start + WAIT));
    assert_eq!(asked.turn(start, true, false), None);
    assert_eq!(asked.turn(start, true, true), Some(Turn::Do(Action::Lock)));
    assert_eq!(asked.due(), None, "done once");
    assert_eq!(asked.turn(start, true, true), None);
}

#[test]
fn pause_waits_for_the_helpers_state_too() {
    let start = Instant::now();
    let mut asked = asked(&connected());
    asked.ask(Action::Pause, start);
    assert_eq!(asked.turn(start, true, true), None);
    asked.helper_read();
    assert_eq!(asked.turn(start, true, true), Some(Turn::Do(Action::Pause)));
}

#[test]
fn an_action_that_waited_too_long_is_not_done_and_says_what_was_missing() {
    let start = Instant::now();
    let almost = start + WAIT.saturating_sub(Duration::from_millis(1));
    let late = start + WAIT;

    // the daemon never said whether it is reached
    let mut asked = asked(&State::Connecting);
    asked.ask(Action::Lock, start);
    assert_eq!(asked.turn(almost, false, false), None);
    assert_eq!(
        asked.turn(late, false, false),
        Some(Turn::Late(
            Action::Lock,
            Message::ProtectionNotConnectedHint
        ))
    );
    assert_eq!(asked.due(), None, "given up once");

    // the daemon is reached, and its state did not come
    let mut asked = self::asked(&connected());
    asked.ask(Action::Lock, start);
    assert_eq!(
        asked.turn(late, true, false),
        Some(Turn::Late(Action::Lock, Message::ActionStateUnknown))
    );

    // the state is known, and the Helper's, which Pause needs, did not come
    let mut asked = self::asked(&connected());
    asked.ask(Action::Pause, start);
    assert_eq!(
        asked.turn(late, true, true),
        Some(Turn::Late(Action::Pause, Message::ActionStateUnknown))
    );
}

#[test]
fn the_wait_is_the_one_the_session_was_started_with() {
    let start = Instant::now();
    let mut asked = Asked::new(None, Duration::from_millis(5));
    asked.ask(Action::Protect, start);
    assert_eq!(asked.due(), Some(start + Duration::from_millis(5)));
}

#[test]
fn without_the_daemon_an_action_does_not_wait() {
    let start = Instant::now();
    let mut asked = asked(&State::NotRunning);
    asked.ask(Action::Lock, start);
    assert_eq!(
        asked.turn(start, false, false),
        Some(Turn::Do(Action::Lock))
    );
}

#[test]
fn of_two_actions_asked_for_while_one_waits_the_last_one_wins() {
    let start = Instant::now();
    let mut asked = asked(&connected());
    asked.ask(Action::Lock, start);
    let later = start + Duration::from_secs(1);
    asked.ask(Action::Protect, later);
    assert_eq!(asked.due(), Some(later + WAIT), "the wait starts again");
    assert_eq!(
        asked.turn(later, true, true),
        Some(Turn::Do(Action::Protect))
    );
    assert_eq!(asked.turn(later, true, true), None, "Lock is not done");
}
