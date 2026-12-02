# 0014: The helper keeps the daemon's configured policy

Status: accepted, 2026-12-01. Amends [ADR 0007](0007-protect-helper.md) (the value check); amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): a hold ends at its baseline, or at the configured value where that is stricter.

## Context
The helper of [ADR 0007](0007-protect-helper.md) sets a parameter without a password when the value only tightens protection, judged against the daemon's current values and the app's own states. It did not know what the administrator configured in `usbguard-daemon.conf`: with `ImplicitPolicyTarget=reject` it still accepted `block`, and with `InsertedDevicePolicy=block` it accepted `apply-policy`. The helper exists to leave the app's own Locked and Paused, not to undo a stricter baseline, and any process in the active session may call it.

## Decision
- The helper refuses a value looser than the one the daemon's configuration file sets (`/etc/usbguard/usbguard-daemon.conf`, the path the upstream unit passes with `-c`), on top of the rules of ADR 0007 (never `allow`; `apply-policy` only while unknown devices are not allowed). The order, strictest first: `ImplicitPolicyTarget` reject, block, allow; `InsertedDevicePolicy` reject, block, apply-policy, keep.
- The helper reads the file on every call, as root, and `usbguard_gui_core::protect::Configured::parse` reads it. A key the file does not set has the daemon's default (`block`, `apply-policy`). A file that cannot be read, or a known key with a value the daemon would not accept, counts as the strictest values (`reject`, `reject`): every loosening is refused, tightening to reject still goes through.
- The decision is pure: `protect::permitted(change, implicit, configured)`. Only the helper's `Reach::configured` touches the file.
- The unit's sandbox is unchanged: the helper runs as root, which owns the file (mode 0600), so reading it needs no capability.
- When the helper refuses, the app's attended change goes to the daemon and its prompt, as for any refused value; an unattended one stops ([ADR 0010](0010-paused-ends-on-its-own.md)).

## Consequences
- A session process cannot use the helper to loosen what the administrator configured. A baseline stricter than the app's own Protected (reject, or `InsertedDevicePolicy=block`) is kept without a prompt only down to what the file says; leaving Locked on such a machine asks for a password.
- The app does not read the file, so it may try the helper for a value that is then refused, and falls back to the daemon.
- An edit to the file takes effect for the helper at its next call, the daemon's at its next start; between the two the helper can be stricter than the running daemon, never looser than the file.
- The helper reads one more file than before, read-only, inside the same sandbox.

## Alternatives
- Reading the running daemon's startup values: the daemon does not expose them; its parameters are the current values, which Paused and Locked change.
- Letting the app read the file and pass it: the app is the caller the check is about.
- Treating an unreadable file as the daemon's defaults: a broken file would then allow a loosening the administrator may have forbidden.
- Storing the baseline in the helper's own state: a second copy that the administrator's edit would not reach.
