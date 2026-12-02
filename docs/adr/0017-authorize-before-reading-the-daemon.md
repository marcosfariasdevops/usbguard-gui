# 0017: The helper asks polkit before it reads the daemon

Status: accepted, 2026-12-02. Amends [ADR 0007](0007-protect-helper.md), [ADR 0011](0011-block-what-paused-let-in.md) and [ADR 0015](0015-apply-rules-with-one-prompt.md) (the order of the value check and the authorization).

## Context
The helper runs as root, and the bus policy lets any user call it; polkit decides who may make a change. ADR 0007, 0011 and 0015 put the value check before polkit, "so a refused value costs nothing". The value check reads the daemon (`getParameter`, `listDevices`, `listRules`), which upstream gives only to the active session (`src/DBus/org.usbguard1.policy` in `third_party/usbguard`: `allow_inactive` and `allow_any` are `no`). The error then told a caller polkit refuses what the helper had read as root (#110):
- `SetParameter(InsertedDevicePolicy, apply-policy)` was refused while Paused was on and "not authorized" otherwise: whether `ImplicitPolicyTarget` is `allow`.
- `BlockDevice(id)` answered with success for a device blocked already, "not connected", "the policy may let in" or "not authorized": which ids are connected, their target and what the rules decide.
- `ApplyRules(expected, ...)` answered "the rules changed" or "not authorized": whether the live rules equal `expected`, so a caller could test guesses of the policy.

The reason for the old order holds only for `ApplyRules`: the `protect` action never prompts, so asking it first costs the user nothing.

## Decision
A caller polkit would never allow gets no answer about the daemon's state: every method asks polkit before it reaches the daemon, and answers such a caller "not authorized" whatever the arguments.
- `SetParameter` and `BlockDevice` ask about `dev.marcosfarias.UsbguardGui.protect` first, without a prompt as before, then read and check.
- `ApplyRules` first asks about `dev.marcosfarias.UsbguardGui.apply` without a prompt and without details (`Authority::may_apply`). A caller that is neither authorized nor offered a prompt (`is_challenge`) is refused there. Then come the checks of ADR 0015, then the prompt with its details, then the check again and the writes: a refused change still costs no prompt.
- A call the helper cannot parse (an unknown parameter or value, a rule that does not parse, a set over the caps) is still refused without asking polkit: that answer depends only on what the caller sent.

## Consequences
- An inactive or remote session, or a system user, learns from the helper only that it is refused. The active session learns what it could already read from `usbguard-dbus`.
- `ApplyRules` asks polkit twice for a change that goes through, once silently and once with the prompt. An administrator's polkit rule for the `apply` action runs for both, the first time without `label` and the counts: a rule that answers no when they are missing refuses every change.
- A refused value still reaches polkit for the `protect` action; that is one call on the bus and nothing the user sees.

## Alternatives
- Narrowing the bus policy to the active session (`at_console`): deprecated, and not what decides elsewhere; polkit already knows who is active.
- One error text for every refusal: the active session needs the reason (the app falls back to the daemon's prompt on a refused value, and says "End Paused first"), and the kind of error would still tell the two apart.
- Asking with the prompt first in `ApplyRules`: a change the helper then refuses would have cost the user a password.
