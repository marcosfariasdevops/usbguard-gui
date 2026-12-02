# 0015: Apply a rule change with one password prompt, through the helper

Status: accepted, 2026-12-02. Amends [ADR 0004](0004-usbguard-over-dbus.md) (one prompt per write) and [ADR 0007](0007-protect-helper.md) (a third helper method, under an action that prompts). Amended by [ADR 0017](0017-authorize-before-reading-the-daemon.md): polkit is asked before the daemon is read.

## Context
A rule change (a preset, an edit, an import) is a series of `appendRule`, `removeRule` and `applyDevicePolicy` calls, and each is its own `auth_admin` prompt with nothing cached ([ADR 0004](0004-usbguard-over-dbus.md)); `apply::Plan::prompts()` counts them, and switching between two presets of 15 rules is about 30 prompts. That makes #23 to #26 unusable.

What upstream offers, checked in `third_party/usbguard` (1.1.4):
- No batch or replace-policy call, over D-Bus or IPC: the interface is `setParameter`, `getParameter`, `appendRule`, `removeRule`, `listRules`, `applyDevicePolicy`, `listDevices` (`src/Library/public/usbguard/Interface.hpp:55-134`, `src/DBus/DBusInterface.xml:15-158`), and the daemon saves the rule file after each append and remove (`src/Daemon/Daemon.cpp:761-775`).
- `usbguard-dbus` asks polkit for the action `<interface>.<method>` about the caller's bus name, with a fixed message and no details (`src/DBus/DBusBridge.cpp:442-557`, called at `:169`, `:188`, `:254`); the three are `auth_admin` for the active session, `no` otherwise (`src/DBus/org.usbguard1.policy:18-41`). Any caller may send to it; polkit decides (`src/DBus/org.usbguard1.conf`).
- `usbguard-dbus` itself is a root IPC client of the daemon (`src/DBus/DBusBridge.hpp:41`, `src/DBus/usbguard-dbus.service.in`, no `User=`); the daemon admits IPC clients by `IPCAllowedUsers`/`IPCAllowedGroups`, `root` by default (`usbguard-daemon.conf.in:145`), and root has no special case (`src/Library/IPCServerPrivate.cpp:291-300`).
- polkit: a root mechanism may pass details to `CheckAuthorization` (polkitd 127 refuses details only from callers that are not "uid 0 or an action owner"), and an action's message may name them as `$(key)`, as Flatpak's and UDisks2's do. `auth_admin_keep` keeps the authorization for the same action and subject for a few minutes "even if the variables passed along with the check are different" (`polkit(8)`).

## Decision
- The helper of [ADR 0007](0007-protect-helper.md) gets a third method, `ApplyRules(label, expected, target, other_inputs, allow_lockout) -> outcome`, under a new polkit action `dev.marcosfarias.UsbguardGui.apply`: `auth_admin` for the active session, `no` for an inactive or remote one. One prompt applies the whole change. Not `auth_admin_keep`: polkit would then let the same caller apply a different rule set without a prompt for a few minutes, and the prompt is where the user sees what is applied.
- The caller sends rule sets, not a plan. The helper does not trust the caller's diff:
  - it parses every line of `target` with the app's rule parser (#33) and refuses the call if one does not parse, or if the set is over 1 MiB or 10 000 rules (the cap presets, raw text and import share, #26); it appends the rule as its own printer writes it, so the daemon stores exactly what was checked;
  - it reads the live rules, devices and `ImplicitPolicyTarget` itself and refuses while Paused is on (`ImplicitPolicyTarget=allow`, #23) or when the live rules are not `expected`, the set the caller journaled;
  - it computes the plan with `core::apply` (append the new rules, then remove the old, then update the connected devices whose outcome changes, allows first), so the policy is old, then old followed by new, then new, and never holds fewer allow rules than either set;
  - it runs the lock-out guard on that plan with the caller's `other_inputs` (non-USB inputs it cannot see) and refuses a lock-out unless `allow_lockout`.
- These checks come before polkit, so a refused call costs no prompt. The helper then asks polkit about the caller's bus name, letting it prompt only when the call carries `ALLOW_INTERACTIVE_AUTHORIZATION`, with the details `label`, `added`, `removed` and `devices`; the counts are the helper's own. The message reads "Authentication is required to apply “$(label)” to the USB policy ($(added) rules added, $(removed) removed, $(devices) devices changed)". After the prompt it lists the rules again and refuses if they changed while it was open. It then writes as root to `usbguard-dbus`, as `SetParameter` does.
- Journal and interruption keep #34's semantics, with the journal still the app's: the app writes it (old and target) before the call and deletes it on success. The helper keeps no state and writes no file (`ProtectHome` stays). A call carries on to the end if the app goes away. A daemon that fails mid-way returns an error and leaves the journal; `apply::pending` says whether old, target or a mix is live, and `resolve` is one more `ApplyRules` call (one prompt) with the live rules as `expected` and the journal's old or target as `target`.
- The app uses the helper whenever it is installed (`protect::installed`). Without it (a Flatpak-only install, a distro package without the helper) the app writes through the daemon as today, one prompt per write, and says how many before it starts. A dismissed or refused helper prompt is reported as such, never followed by the per-write fallback.
- The app calls `ApplyRules` with no D-Bus timeout: the prompt waits for the user.

## Consequences
- Applying a preset, an edit or an import is one password prompt with the helper; resolving an interrupted change is one more.
- The helper no longer only tightens: `ApplyRules` loosens too, behind `auth_admin`. Code in the user's session can ask for the prompt with any rule set and any label, as it can already ask `usbguard-dbus` for a prompt per rule; it cannot apply anything without the administrator's password. The label is the caller's word until #30; the counts are not. The glossary entries Helper and Password prompt change with the implementation.
- The helper writes as root, which polkit allows without asking. An administrator's polkit rule that restricts `org.usbguard.Policy1.appendRule` does not cover the helper: they restrict `dev.marcosfarias.UsbguardGui.apply` too, and its rules can read `label` and the counts (`action.lookup`). The same already holds for `SetParameter`.
- `Plan::prompts()` is 1 with the helper; the count stays for the fallback.
- The helper's attack surface grows by the rule parser, run as root on input from the session. It is pure Rust with no I/O, tested in `core`.
- #30 extends this method: with presets in a root-owned store the helper reads the target and its name itself (an `ApplyPreset(id)` under the same action), so the prompt names a preset the session could not have changed.

## Alternatives
- A batch call in USBGuard: none exists, and one added upstream would raise the minimum version far above 1.1.2.
- `auth_admin_keep` on the helper's action, or a polkit rule granting the daemon's actions with `_keep`: polkit keeps it whatever the details, so a second change gets through unseen; on the daemon's actions it is also blind to what is written and changes USBGuard's own file.
- The helper talking to the daemon's IPC through `libusbguard`: a C++ library (with `libqb`) to link and a build dependency in every package, the same reach as `usbguard-dbus` (both are root IPC clients under `IPCAllowedUsers`), and still no batch call.
- The helper executing the caller's plan (rule ids and text): a stale or forged diff would be written as root; recomputing from the live rules is cheap.
- A journal in the helper (`/var/lib`, `StateDirectory`): state in a root service, and two journals to reconcile; the app's journal already settles every interruption, because `resolve` works from the live rules.
- Writing `rules.conf` and restarting the daemon: edits the policy behind the daemon's back, and the restart re-applies `PresentDevicePolicy` to every connected device.
- A second helper for rules: two root services to ship and secure; #30 asks to extend the one there is.
