# 0010: Paused is a hold the app keeps and ends, through the helper

Status: accepted, 2026-12-01; amended by [ADR 0011](0011-block-what-paused-let-in.md), which blocks the devices Paused let in. Builds on [ADR 0007](0007-protect-helper.md) and [ADR 0009](0009-settings-and-state.md).

## Context
Paused loosens protection (`ImplicitPolicyTarget=allow`); forgetting it on is the main risk of the feature, and so is a Paused that outlives the app (#13). The daemon has no timer: it keeps a parameter until something sets another. Ending Paused is turning protection back on, so it may go through the helper with nobody at the keyboard ([ADR 0007](0007-protect-helper.md)); starting it is a loosening, so it always asks for a password.

## Decision
- Choosing Paused asks how long: 5, 15 or 60 minutes, 15 by default. There is no "until resumed", and the helper is required to offer it (the tray and the drawer leave Paused out without it).
- When the daemon accepts Paused, the app stores a hold in the state file: the values to go back to (the baseline it judges the state by), and the deadline in seconds since the epoch (`core::keeper`, `core::store::Hold`).
- The app is the timer. A one-second timer in the window code calls `core` while Paused; at the deadline `core::keeper` asks the connection loop for an unattended change to the baseline, which uses only the helper. The deadline is read against the wall clock, so it holds after the computer slept.
- On start, a hold read from the state file is the baseline the first state is judged by. A daemon that is Paused then, past its deadline or with none, is returned to the baseline at once and the user is told with a notification; one still inside its deadline carries on. An allowing state with no hold at all is the administrator's own baseline (Custom) and is left alone: there is nothing to go back to.
- A Paused made by something else while the app runs gets the default length from the moment the app sees it.
- Quitting while Paused ends it first, through the helper. When it cannot, the Quit dialog says so and offers Quit Anyway; the app also tries once more when Qt is about to quit, for a session ending, waiting at most three seconds for the helper.
- A failed end (no helper, the helper refuses, the daemon is stopped) leaves the tray in the error state, never Protected, and is tried again every 30 seconds while the app runs.
- When Paused ends, a notification lists the devices that were allowed while it was on, each with Block and Allow Always. A keyboard or other input device allowed while Paused is notified at once, as the stick that types is what Paused opens the door to. The screen lock ending Paused is #16's: the hold already carries `screen_lock` for it.

## Consequences
- A Paused the app cannot end (it was killed, the helper is gone) lasts until the app is next started. Nothing the helper or the daemon holds ends it: the helper keeps no state ([ADR 0007](0007-protect-helper.md)).
- Devices that were let in during Paused stay allowed after it ends; only the next unknown device is blocked. Blocking them after a grace period needs a helper method to authorize a device without a prompt, which this ADR does not add (#61).

## Alternatives
- A timer in the helper: protection would come back even with the app dead, but the helper would hold state and a clock, and it is meant to have one method and no state.
- A temporary rule or a transient systemd timer: more moving parts outside the app for the same guarantee, and a rule cannot express "no rule matches".
