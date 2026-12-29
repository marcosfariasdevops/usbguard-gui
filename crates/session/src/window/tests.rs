//! The rules of the window and the app's life, on their own.

use super::*;

const fn launch(autostarted: bool, queued: bool, without_icon: bool) -> Launch {
    Launch {
        autostarted,
        queued,
        without_icon,
        action: None,
    }
}

#[test]
fn launched_from_the_menu_the_window_shows_whatever_the_setting() {
    for minimized in [false, true] {
        let mut window = Window::new(launch(false, false, false));
        assert_eq!(window.start(minimized), Some(Order::Show));
        assert!(!window.waiting());
    }
}

#[test]
fn autostarted_and_minimized_stays_out_of_sight_and_shows_when_no_icon_came() {
    let mut window = Window::new(launch(true, false, false));
    assert_eq!(window.start(true), None);
    assert!(window.waiting());
    assert_eq!(window.waited(), Some(Order::Show));
    // once
    assert_eq!(window.waited(), None);
}

#[test]
fn autostarted_and_minimized_stays_out_of_sight_when_the_icon_came() {
    let mut window = Window::new(launch(true, false, false));
    assert_eq!(window.start(true), None);
    window.icon(true);
    assert_eq!(window.waited(), None);
}

#[test]
fn autostarted_without_minimized_shows() {
    let mut window = Window::new(launch(true, false, false));
    assert_eq!(window.start(false), Some(Order::Show));
}

#[test]
fn a_frontend_that_runs_in_the_background_without_an_icon_waits_for_none() {
    let mut window = Window::new(launch(true, false, true));
    assert_eq!(window.start(true), None);
    assert!(!window.waiting());
    assert_eq!(window.waited(), None);
}

#[test]
fn closing_hides_while_an_icon_is_shown_and_quits_without_one() {
    let mut window = Window::new(launch(false, false, false));
    assert_eq!(window.closed(), Order::Quit { code: 0 });
    window.icon(true);
    assert_eq!(window.closed(), Order::Hide);
    // the panel went away
    window.icon(false);
    assert_eq!(window.closed(), Order::Quit { code: 0 });
}

#[test]
fn closing_hides_in_a_frontend_that_runs_in_the_background_without_an_icon() {
    let window = Window::new(launch(false, false, true));
    assert_eq!(window.closed(), Order::Hide);
}

#[test]
fn an_app_that_only_shows_its_window_quits_with_it_until_it_takes_over() {
    let mut window = Window::new(launch(false, true, true));
    window.icon(true);
    assert_eq!(window.closed(), Order::Quit { code: 0 });
    window.acquired();
    assert_eq!(window.closed(), Order::Hide);
}

#[test]
fn an_app_that_only_shows_its_window_shows_it_even_when_autostarted() {
    let mut window = Window::new(launch(true, true, false));
    assert_eq!(window.start(true), Some(Order::Show));
}

#[test]
fn quit_asks_and_says_how_long_paused_has_left() {
    let reason = |paused_minutes, background| {
        Order::ConfirmQuit(QuitReason {
            pause_until_logout: false,
            paused_minutes,
            background,
        })
    };
    let mut window = Window::new(launch(false, false, false));
    assert_eq!(window.quit(), reason(None, true));
    window.paused_left(Some(14 * 60 + 1));
    assert_eq!(window.quit(), reason(Some(15), true));
    window.paused_left(Some(0));
    assert_eq!(window.quit(), reason(None, true));
    assert_eq!(Window::quit_confirmed(), Order::Quit { code: 0 });
}

#[test]
fn a_ui_that_failed_quits_with_code_1() {
    assert_eq!(ui_failed(), Order::Quit { code: 1 });
}

#[test]
fn quit_in_an_app_that_only_shows_its_window_says_another_app_notifies() {
    let mut window = Window::new(launch(false, true, false));
    let Order::ConfirmQuit(reason) = window.quit() else {
        panic!("Quit does not ask");
    };
    assert!(!reason.background);
    assert_eq!(
        reason.message(),
        Message::QuitExplained {
            minutes: 0,
            background: false,
        }
    );
    window.acquired();
    let Order::ConfirmQuit(reason) = window.quit() else {
        panic!("Quit does not ask");
    };
    assert!(reason.background);
}
