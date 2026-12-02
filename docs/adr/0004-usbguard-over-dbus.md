# 0004: Talk to USBGuard over D-Bus only, writes through polkit

Status: accepted, 2026-12-01; partly superseded by [ADR 0007](0007-protect-helper.md), which lets a change that only tightens protection happen without a prompt; amended by [ADR 0015](0015-apply-rules-with-one-prompt.md), which applies a whole rule change with one prompt through the helper, and by [ADR 0017](0017-bridge-and-daemon-apart.md), which tells the bridge without its daemon apart from a missing service and no longer calls a rule it cannot read an incompatible daemon.

## Context
The GUI has to read devices, rules and parameters from `usbguard-daemon`, change them, and follow its events. The daemon offers two ways in: its IPC socket, used by the `usbguard` CLI, and `usbguard-dbus`, a bridge on the system bus that checks each call with polkit. The app must never run as root and never edit `/etc/usbguard/rules.conf` behind the daemon's back.

What follows was checked against the pinned upstream source (`third_party/usbguard`, 1.1.4) and its history back to 1.1.2.

## Decision
- The app talks to the daemon only over D-Bus, through `usbguard-dbus` (bus name `org.usbguard1`) and its three interfaces:

  | Interface | Object path | Used for |
  |---|---|---|
  | `org.usbguard1` | `/org/usbguard1` | `getParameter`, `setParameter` (`InsertedDevicePolicy`, `ImplicitPolicyTarget`), the signals `PropertyParameterChanged` and `ExceptionMessage` |
  | `org.usbguard.Policy1` | `/org/usbguard1/Policy` | `listRules`, `appendRule`, `removeRule`; no signals, so rule changes made elsewhere are only seen by listing again |
  | `org.usbguard.Devices1` | `/org/usbguard1/Devices` | `listDevices`, `applyDevicePolicy`, the signals `DevicePresenceChanged`, `DevicePolicyChanged`, `DevicePolicyApplied` |

- Generating a policy from connected devices happens in Rust in `crates/core`, from `listDevices` and the rule model, not by calling `usbguard generate-policy`.
- Minimum USBGuard: 1.1.2. The interface, the polkit actions and the rule grammar are the same in 1.1.2, 1.1.3 and 1.1.4. The one change: from 1.1.3 the daemon asks polkit to prompt only when the call carries the D-Bus flag `ALLOW_INTERACTIVE_AUTHORIZATION`, and 1.1.2 always lets it prompt. The app sets that flag on every write, so both behave alike. D-Bus exposes no daemon version, so at connect the app checks that the three interfaces and their methods exist and reports an incompatible daemon otherwise; the packages require `usbguard >= 1.1.2` from the distro. The app does not ship its own daemon.
- The polkit actions and their defaults (`src/DBus/org.usbguard1.policy`, identical since 1.1.2):

  | Action | Active session | Inactive or other |
  |---|---|---|
  | `org.usbguard.Policy1.listRules` | yes | no |
  | `org.usbguard.Devices1.listDevices` | yes | no |
  | `org.usbguard1.getParameter` | yes | no |
  | `org.usbguard.Policy1.appendRule` | auth_admin | no |
  | `org.usbguard.Policy1.removeRule` | auth_admin | no |
  | `org.usbguard.Devices1.applyDevicePolicy` | auth_admin | no |
  | `org.usbguard1.setParameter` | auth_admin | no |

  Writes are `auth_admin`, not `auth_admin_keep`: every write call is its own password prompt, nothing is cached. The daemon passes polkit only the action id and a fixed message, no details, so a polkit rule cannot tell tightening from loosening. No write can happen unattended (a timer, the lock screen, an inactive session); the features that need that wait for #40. A change of many rules counts its prompts and tells the user before starting (#34).
- A polkit denial, a dismissed prompt and a missing `org.usbguard1` are distinct, typed errors that the UI shows; none of them is a panic or a silent retry.
- First run with no policy. `org.usbguard1.service` is bus-activatable and `usbguard-dbus.service` requires `usbguard.service`, so calling the bus name while the daemon is stopped starts the daemon; with the defaults (`ImplicitPolicyTarget=block`, `PresentDevicePolicy=apply-policy`) and an empty policy that blocks every connected device, the USB keyboard included. Therefore:
  - the app never calls `org.usbguard1` unless `NameHasOwner` says it already runs; an activatable but stopped service is reported, not started;
  - daemon running: the app generates a policy from the connected devices, shows it for review, applies it over D-Bus (#34) and then allows the present devices with `applyDevicePolicy`;
  - daemon stopped: the app shows the generated rules and a command the user copies and runs to install them before starting the daemon, and the command to start it. It never runs either command itself, and it never suggests starting the daemon while the policy would block a connected input device.
- Preset files in the user's home need no authentication: they are not a security boundary, since anything in the session can edit them. Applying one still goes through the polkit-checked writes above. #30 covers a tamper-proof store.
- The GUI never runs as root and never reads or writes `rules.conf` or `usbguard-daemon.conf`.

## Consequences
- Everything the app does is authorized by the daemon's own polkit actions; an administrator's polkit rules apply to the app as to any other client.
- One prompt per write makes multi-rule changes tiresome until #40 decides how to batch or pre-authorize them.
- The Policy interface has no signals, so the rules page polls `listRules` to notice changes made with the CLI.
- Device ids change when the daemon restarts: on `NameOwnerChanged` the app lists devices again and drops the ids it held.
- Without `usbguard-dbus` installed and its service enabled, the app can only explain how to install it.
- Detection uses only the bus (`NameHasOwner`, `ListActivatableNames`), so it also works from the Flatpak sandbox where the system bus is reachable (#38).

## Alternatives
- The `usbguard` CLI as the backend: its socket access is set by `IPCAllowedUsers`/`IPCAllowedGroups` in the daemon's config, so a user either can do everything without a prompt or nothing; parsing its text output is fragile; and it cannot run from the Flatpak sandbox.
- D-Bus with a CLI fallback: two code paths and two authorization models to test, and the fallback would bypass polkit.
- Password prompts on preset edits: the files stay editable by anything in the session, so the prompt protects nothing; the prompt belongs to applying, which the daemon already checks.
- A privileged helper of our own for every write: one prompt per change instead of per rule, but a root service to ship and secure; left to #40 and #30, where it is needed.
- Bundling USBGuard 1.1.4 with the GUI: replaces the distro's security daemon and makes us responsible for its security updates on every distro and architecture, for no change the app uses.
