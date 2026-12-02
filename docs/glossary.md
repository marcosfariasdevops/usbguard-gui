# Glossary

The words the interface uses, each for one thing, with the meaning USBGuard gives it. A string, an issue or a doc that names one of these things uses the word in the first column and not one under "Avoid". A new word for a new concept goes here before it goes into a string. On a button or a menu item the KDE HIG's title case applies (Allow Always); inside a sentence the term is written as below.

## What the user does to a device

USBGuard decides a device by its rule's target: allow, block or reject ([ADR 0004](adr/0004-usbguard-over-dbus.md)). The app offers two of the three.

| Term | Means | Avoid |
|---|---|---|
| **Allow** | Let this device work now. The daemon authorizes the connected device and writes no rule, so the next time it is plugged in the policy decides again. | Allow once, Allow this time, Authorize, Unblock, Enable, Trust |
| **Allow always** | Add a rule that allows this device and then allow it now. The rule matches the device by its ID, name, serial and interfaces in any port, unless "only in this port" is ticked; a device without a serial reads "any device of this model". | Trust, Whitelist, Remember, Always allow, Permanent allow |
| **Block** | Keep this device from working, and keep it blocked next time: the daemon writes a block rule for it. The device stays connected but unusable until someone allows it. | Keep blocked, Deny, Disable, Deauthorize, Ban, Blacklist |
| **Reject** | USBGuard's third target: block the device and remove it from the system, so it is gone until it is plugged in again. The app shows it when it describes a rule or a setting that uses it (as "Reject"), and does not offer it as a device action. Block never means reject. | Remove, Eject, Disconnect |

## Protection states

The state of the computer as a whole, derived from two daemon parameters: `InsertedDevicePolicy` (what happens to a device plugged in from now on) and `ImplicitPolicyTarget` (what happens to a device no rule matches). A state is not stored: the daemon returns to its configuration when it restarts.

| Term | Means | Avoid |
|---|---|---|
| **Protected** | The daemon runs with the values the app found at start, normally `InsertedDevicePolicy=apply-policy` and `ImplicitPolicyTarget=block`: the policy decides, and a device it does not know is blocked. | Secure, Safe, Armed, On, Enabled |
| **Locked** | `InsertedDevicePolicy=block`: every device plugged in from now on is blocked, whatever the policy says. Devices already connected keep working. It says nothing about the screen lock. | Lockdown, Strict, Unplugged; "Locked" for the screen (write "screen lock" or "screen is locked") |
| **Paused** | `ImplicitPolicyTarget=allow`: a device no rule matches is allowed when plugged in. Explicit block rules still apply and devices already blocked stay blocked. It always ends on its own. | Disabled, Off, Unprotected, Snoozed, Open |
| **Custom** | Any other combination of the two parameters, for example an administrator's baseline that allows unknown devices. Never shown as Protected. | Unknown, Other, Modified |
| **Not connected** | The app cannot reach `org.usbguard1` on the system bus: the USBGuard service is not running or `usbguard-dbus` is not installed. The app does not know the state, so it shows none of the four above. | Offline, Disconnected, Stopped |

## What the policy is made of

| Term | Means | Avoid |
|---|---|---|
| **Device** | A USB device as the daemon lists it: an ID (vendor and product), a name, a serial number (often empty), a hash, its interfaces and the port it is in. Built-in keyboards and touchpads, and Bluetooth input, are not USB devices and never appear. A device is **allowed**, **blocked** or **rejected** at any moment. | Peripheral, Gadget, Stick, Hardware |
| **Rule** | One line of the policy: a target (allow, block or reject) and the attributes a device must have to match it (ID, name, serial, hash, port, interfaces, conditions). A rule with no attribute matches every device. The first rule that matches a device decides it. | Entry, Filter, Exception |
| **Policy** | The ordered list of rules the daemon holds now (the live policy), and so what it does with a device it has seen before. | Ruleset, Config, Whitelist, Profile |
| **Default for unknown devices** | The target for a device no rule matches: the daemon's `ImplicitPolicyTarget`, block unless changed. In Paused it is allow. | Implicit target, Fallback, Default rule |
| **Preset** | A named, complete set of rules the app keeps for one user, such as "Home dock" or "Travel". Only one is active at a time (the **active preset**); **Apply** moves the live policy to it. The active preset shows **modified** when the live policy no longer equals it. Allow always also adds its rule to the active preset, but only while it is not modified. Its rules are added, changed, moved and deleted one at a time in its list, in the order the first match wins; that saves the preset and writes nothing to USBGuard until it is applied. A preset is not the policy: the daemon knows nothing of presets. | Profile, Template, Scheme, Mode |
| **Rule text** | A preset written out in USBGuard's rule language, as a rule file holds it: one rule per line, with its comments and blank lines. **Edit as Text** opens it, the advanced view beside the preset's list of rules. Text with a line that is not a rule, a NUL, or more than 1 MiB or 10 000 rules is not saved, and the message names the line, column and word where it fails. A clause the list does not describe (a condition, a label) stays in the text through edits in either view. | Raw text, Source, Code, Advanced mode, Script |
| **Import** | Make a new preset from a USBGuard rule file the user picks: named after the file (with a number when the name is taken), never applied. A file over 1 MiB or 10 000 rules, that is not a regular file, not UTF-8 text, or has a line that is not a rule is refused, and the message names the line, column and word. Applying it later shows the diff first like any preset. | Load, Open, Restore, Install |
| **Export** | Write a preset to a file the user picks, as a USBGuard rule file (`.conf`, what `rules.d` reads) with its comments. A preset with a line the app does not understand is not exported. Nothing is written to USBGuard. | Save as, Backup, Dump, Share |
| **Apply** | Move the live policy to a preset: the app shows the rules added, removed and moved first, then writes them through USBGuard (never the rule file) and updates the connected devices, so they follow the preset without a re-plug. One password prompt with the helper, else one per write, counted before it starts ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). Refused while Paused ("End Paused first"); Locked does not stop it. Every live rule the preset lacks is removed, including an administrator's rules in `rules.d` ([ADR 0012](adr/0012-presets-one-file-each.md)). | Load, Activate, Switch to, Restore, Deploy |
| **Active preset** | The preset the live policy was last moved to by Apply, kept between runs; none until a preset is applied or the live policy is saved as one, which makes that new preset active. An apply left unfinished makes its preset active when the change is finished, and keeps the one before when the old rules are put back. A preset that is deleted or cannot be read is no longer active. | Current preset, Selected preset, Enabled preset |
| **Modified** | What the active preset shows when the live policy no longer equals it: its rules, in order, are not the ones USBGuard lists (comments and blank lines do not count). Another tool changed the rules, a change was made in the app while it was modified, or the preset's own rules were edited and it was not applied since. | Dirty, Changed, Out of sync, Drifted |
| **Save into preset** | Make a modified active preset hold the live policy's rules, so it is active again. Nothing is written to USBGuard. | Update preset, Overwrite, Sync, Commit |
| **Re-apply preset** | Apply the modified active preset again, so the live policy equals it. | Reset, Revert, Reload |
| **Port** | A physical USB socket on the computer, empty or not, with its USB 2 and USB 3 halves counted as one. A port in a rule is the kernel's name for it (`via-port`, such as `1-2`), which can change when the computer restarts; the app shows the socket and writes the name. | Connector, Slot, Socket, Jack, Interface (an interface is part of a device) |
| **External device** | A device in a port the user can plug into: its connect type is anything but `hardwired`, which the kernel reads from the firmware (a type the app cannot tell counts as external). The first-run policy leaves external devices and storage devices unticked; a root hub is never a choice. | Removable, Outside device |
| **Hub** | A device with ports of its own, such as a dock. Devices in its ports are "behind" it. | Dock (only for the product), Splitter |
| **Rule template** | A few rules about one port that the app writes first in the active preset: **Block everything**, **Only devices I list** or **Only a kind of device** (every part of the device must be of the kind), each blocking the rest of the port. Its rules carry a label with the port, so the app finds the template again and offers **Regenerate** when the computer names the port differently. Nothing changes until the preset is applied. | Port rule, Port policy, Port filter |
| **Port layout** | A named set of corrections to the ports, such as "Laptop alone" or "Laptop + dock"; one is active and the user switches by hand. Without one the ports are where the firmware puts them ([ADR 0016](adr/0016-port-corrections.md)). | Profile, Port preset (a preset is a policy), Scheme |
| **Reset to Firmware** | Undo the user's corrections to a port, or to every port: its side, place along the side, name and whether it is hidden come back from what the firmware says ([ADR 0016](adr/0016-port-corrections.md)). Nothing in USBGuard changes. | Restore defaults, Revert, Factory reset |

## The app and its prompts

| Term | Means | Avoid |
|---|---|---|
| **USBGuard** | The software that decides: the service `usbguard-daemon`, which runs without the window. The app is its interface. | Daemon, Backend, Firewall, Server |
| **Tray icon** | The app's icon in the panel's system tray. Its shape and text show the protection state; its menu opens the window, changes the state, lists the devices and quits the app. | Systray, Applet, Indicator, Widget |
| **Helper** | `usbguard-gui-helper`, the small service that turns protection back on without a password prompt ([ADR 0007](adr/0007-protect-helper.md)) and applies a whole rule change behind one password prompt that names it ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). Without the password it can only tighten. | Daemon, Backend, Agent |
| **Password prompt** | The system's authentication dialog (polkit). Every change to the policy, and Paused, asks for it, and nothing is cached ([ADR 0004](adr/0004-usbguard-over-dbus.md)). With the helper installed a rule change (a preset, an edit, an import) is one prompt, and settling an unfinished change one more; without it, one prompt per rule written or removed and per device changed, and the app says how many before it starts ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). Turning protection back on goes through the helper and does not ask ([ADR 0007](adr/0007-protect-helper.md)). | Sudo, Root, Admin login, Privileges |
