# 0011: The helper blocks what Paused let in, once the policy would not

Status: accepted, 2026-12-01. Amends [ADR 0007](0007-protect-helper.md) (a second helper method) and [ADR 0010](0010-paused-ends-on-its-own.md) (devices let in stay allowed). Amended by [ADR 0019](0019-authorize-before-reading-the-daemon.md): polkit is asked before the daemon is read; amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the devices Paused let in are read from the Helper's hold, and the session reconciles when no frontend ran as Paused ended.

## Context
The daemon applies its policy to a device as it appears. Ending Paused changes `ImplicitPolicyTarget` back, so the next unknown device is blocked, but a device Paused let in stays allowed ([ADR 0010](0010-paused-ends-on-its-own.md)): the stick that types keeps typing. Blocking a connected device is `applyDevicePolicy`, an `auth_admin` call, and Paused usually ends with nobody at the keyboard (#61). The helper of [ADR 0007](0007-protect-helper.md) has one method, `SetParameter`, and its value check knows only parameters.

## Decision
- The helper gets a second method, `BlockDevice(id)`, under the same polkit action `dev.marcosfarias.UsbguardGui.protect`. It authorizes a connected device as `block` without writing a rule (`permanent` false), so the next time it is plugged in the policy decides again.
- Its value check (`usbguard_gui_core::protect::blockable`), made before polkit is asked (after it since [ADR 0019](0019-authorize-before-reading-the-daemon.md)): `ImplicitPolicyTarget` is not `allow` (Paused is over), and the daemon's rules, evaluated as for a device plugged in now (`guard::fate`), are certain to block or reject the device. A device a rule allows, or may allow under a condition that cannot be evaluated offline, is refused; so is one that is not connected. A device that is blocked already is left as it is.
- When Paused ends and the helper is installed, the app waits a grace period of 60 seconds (`keeper::GRACE_SECONDS`), in which the notification for each device it let in still offers Allow Always, then asks the helper to block the devices this run saw let in (`keeper::block_let_in`). A device that Allow Always or a rule now allows is refused by the helper and stays. A new Paused, or losing the daemon, cancels the block.
- The lock-out guard decides first: a device whose block would leave no keyboard or mouse (`guard::after_blocking`) is kept allowed, and the user is told it was.
- Without the helper nothing is blocked and the notification does not say anything will be.

## Consequences
- After Paused, a device no rule matches is blocked whether it was plugged in before or after it ended, apart from the last keyboard or mouse.
- Code in the user's active session can block, without a password, a connected device the policy would not let in anyway. It cannot block a device a rule allows, so it cannot take away a keyboard or mouse the policy lets in; that is no more than re-plugging the device would do.
- The check and the block are separate calls to the daemon, so a rule added in between (with its prompt) is not seen: the device is blocked until it is re-plugged, and the rule then allows it.

## Alternatives
- Rejecting instead of blocking: the device leaves the system and cannot be allowed from the device list until it is plugged in again.
- Writing a block rule: Allow Always would then have to replace it, and a device the user meant to plug in only once would leave a rule behind.
- Letting the helper block any device: a session process could block the user's own keyboard without a password.
- Asking the daemon with its prompt: nobody is there to answer it when Paused ends on its own.
