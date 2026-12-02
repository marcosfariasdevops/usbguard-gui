# Security

USBGuard GUI changes which USB devices a computer accepts, and ships a root helper and polkit actions, so a flaw in it can weaken the protection USBGuard gives. Please report one privately.

## Reporting a vulnerability

Use GitHub's [private vulnerability reporting](https://github.com/marcosfariasdevops/usbguard-gui/security/advisories/new) (the repository's Security tab, "Report a vulnerability"). Do not open a public issue or pull request for it.

Say what an attacker can do, on which version and package, and how to reproduce it. The fix and the advisory are published together, and you are credited unless you ask not to be.

These are in scope:
- the app letting in a device the policy or the protection state should keep out, or blocking protection from coming back after Paused;
- the helper `usbguard-gui-helper`, its D-Bus interface and its polkit actions (`packaging/helper/`): anything that lets a user loosen the policy or change the saved presets without the password prompt;
- leaking a device's serial number or other data the app promises not to store.

A flaw in USBGuard itself (the daemon, `usbguard-dbus`, the rule language) goes to the [USBGuard project](https://github.com/USBGuard/usbguard/security).

## Supported versions

Only the latest release gets security fixes.
