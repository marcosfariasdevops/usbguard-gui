# 0020: Presets in a root-owned store, written and applied through the helper

Status: accepted, 2026-12-02; amended by [ADR 0021](0021-disabled-rules-in-presets.md) (version 2 of the file holds disabled rules, and `SavePreset` carries them as `# off: ` comments) and [ADR 0022](0022-preset-names-and-draft-provenance.md) (names as the prompt shows them, a new preset's own prompt and the moved count of a save, which file is a saved preset's draft, the active preset through Save and while the store is read). Amends [ADR 0007](0007-protect-helper.md) (the helper keeps files), [ADR 0012](0012-presets-one-file-each.md) (the file in the data directory becomes a draft) and [ADR 0015](0015-apply-rules-with-one-prompt.md) (`ApplyPreset`, and `ApplyRules` no longer shows the caller's label). Builds on [ADR 0019](0019-authorize-before-reading-the-daemon.md); amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the active preset is the Helper's, not a key of each user's state file.

## Context
A preset is a file in the user's data directory ([ADR 0012](0012-presets-one-file-each.md)): any process of the user can rewrite it at any time, with no password and nothing to see. The next time the user applies "Home dock" they approve whatever the file holds by then. The one prompt of [ADR 0015](0015-apply-rules-with-one-prompt.md) does not help: its label is the caller's word, so a process can also call `ApplyRules` itself with any rules and the label "Home dock" (#30).

Threat model, the one of [ADR 0007](0007-protect-helper.md): the attacker runs code in the user's session and wants a device it controls let in. It can do what the user can without a password: read and write the user's files, call the helper, draw windows, start the app or a changed copy of it. It does not have the administrator's password and is not root. Root, and whoever holds the password, can change the policy directly and is not defended against.

What can be trusted follows from that:
- Nothing the app draws: the diff before an apply is drawn by a process of the session, and so is any dialog the app adds.
- The password prompt, as far as the desktop protects it: the polkit agent shows the action's message, one sentence with the details the helper passes ([ADR 0015](0015-apply-rules-with-one-prompt.md)). It cannot hold a list of rules. On X11 any client can draw over it or read the keys typed into it; nothing here stops code that reads the password.
- What root wrote and only root can write.

So a diff cannot be made tamper-proof, but a name can: if only a password-approved change can alter what a name stands for, a prompt that carries that name and the helper's own counts tells the user what they are approving.

The helper today has no state and writes no file ([ADR 0007](0007-protect-helper.md), [ADR 0015](0015-apply-rules-with-one-prompt.md)), and its unit has `ProtectSystem=strict` (`packaging/helper/usbguard-gui-helper.service`). The Flatpak reaches the helper of a host package by its bus name and can read nothing under `/var` ([ADR 0005](0005-flatpak-sandbox.md)).

## Decision
### The store
- Saved presets live in `/var/lib/usbguard-gui/presets/<id>.toml`, one file each in the format of [ADR 0012](0012-presets-one-file-each.md) and [ADR 0021](0021-disabled-rules-in-presets.md) (`version` 1 or 2, `name`, `rules`, `disabled`; ids, names and the caps as there, read by `core::presets`). The directory is `root:root` mode 0700 and the files 0600: rules hold serial numbers, and the daemon gives its own rules only to the active session (`src/DBus/org.usbguard1.policy` in `third_party/usbguard`).
- Only the helper (`crates/helper`) reads and writes it; the app reaches it through the helper, natively and in the Flatpak alike. The helper writes as [ADR 0009](0009-settings-and-state.md) does (a temporary file in the same directory, flushed, renamed). It refuses to use a store that is a symbolic link, is not owned by root or is writable by group or others, and opens the files without following links. At most 100 presets.
- The store is the machine's, not one user's: the policy it feeds is the machine's, and a change needs the administrator's password whoever asks. Every active session sees the same presets. The active preset stays the `active-preset` key of each user's state file.
- A stored file that cannot be read is listed as damaged with its reason, never applied and never rewritten; the administrator repairs it as root or deletes it through the helper.

### Drafts
- The file in the user's data directory ([ADR 0012](0012-presets-one-file-each.md)) stays, unchanged in format, as a **draft**: unsaved changes to the saved preset of the same id, or a preset that was never saved. Editing, importing, generating from the connected devices and the rule Allow always adds to the active preset all write the draft and ask for nothing, as today.
- A draft says nothing to USBGuard and cannot be applied. **Save** sends it to the helper (one password prompt); once the store holds it the draft file is removed. A preset with a draft shows that it has unsaved changes, and the app's diff for a save is between the store's copy and the draft.
- Without a helper that has these methods (a Flatpak-only install, an older host package) there is no store: presets are the files of ADR 0012, applied as [ADR 0015](0015-apply-rules-with-one-prompt.md) says, and the Presets page says they are not protected against other programs of the user.

### Helper methods and polkit actions
All on `dev.marcosfarias.UsbguardGui.Helper1`, added beside the three there are; no signature changes, since a Flatpak may talk to an older or newer host helper. Every method asks polkit about the caller's bus name before it reads the store or the daemon, and answers a caller polkit would never allow "not authorized" and nothing else ([ADR 0019](0019-authorize-before-reading-the-daemon.md)). Every prompting action is `auth_admin` for the active session and `no` otherwise, never `auth_admin_keep` (the reason of ADR 0015).

| Method | polkit action (`dev.marcosfarias.UsbguardGui.` and) | What it does |
|---|---|---|
| `ListPresets() -> [(id, name, rules, problem)]`, `ReadPreset(id) -> (name, rules)` | `read-presets`: `yes` for the active session, no prompt | Reads the store. `rules` in the list is a count; `problem` is empty or why the file is damaged. |
| `SavePreset(id, name, rules) -> id` | `save-preset` | Writes one preset. An empty `id` makes a new one: the helper makes the id from the name (ADR 0012) and returns it. For an existing id the name must be the stored one. `rules` passes the checks of `ApplyRules` (every line parses, the caps) and is stored as the helper's printer writes it. |
| `RenamePreset(id, name)` | `rename-preset` | Rewrites the name only. |
| `DeletePreset(id)` | `delete-preset` | Removes the file, damaged or not. |
| `ApplyPreset(id, expected, target, other_inputs, allow_lockout) -> outcome` | `apply-preset` | `ApplyRules` with the target read from the store. `target` is the rules the caller read and journaled; the helper refuses when it is not what the store holds. Every other check, the order, the second look after the prompt and the journal are those of ADR 0015 and ADR 0019. |

The messages, with details the helper computes itself (the name is the stored one, cleaned and cut as the label is today; counts are against the stored copy for a save, against the live rules for an apply; `allowing` is how many of the added rules allow):
- `save-preset`: "Authentication is required to save the USB preset “$(name)” ($(added) rules added, $(allowing) of them allow; $(removed) removed)". For a new preset every rule is added.
- `rename-preset`: "Authentication is required to rename the USB preset “$(was)” to “$(name)”". A rename is its own action so that two presets cannot swap names behind a prompt that reads like a save of nothing.
- `delete-preset`: "Authentication is required to delete the USB preset “$(name)”".
- `apply-preset`: "Authentication is required to apply the preset “$(name)” to the USB policy ($(added) rules added, $(allowing) of them allow; $(removed) removed; $(devices) devices changed)".
- `apply` (`ApplyRules`) changes to "Authentication is required to apply rules that are not a saved preset to the USB policy (…the same counts…)". Its `label` argument stays in the signature and is no longer shown, so no caller can make that prompt name a preset. The app keeps `ApplyRules` for settling an unfinished change with the old rules and for the fallback above.

After a save, rename or delete prompt the helper reads the stored copy again and refuses if it changed while the prompt was open, as `ApplyRules` does with the live rules.

### What the user sees before authenticating
- In the app: the full diff, rule by rule, as today, now between the live policy and the store's copy read through the helper. It is a convenience, not a proof (see the threat model).
- In the password prompt: which preset, by the name the store holds, and what it changes as counts. A prompt that names a preset can only come from `ApplyPreset` or a store write, so "apply the preset “Home dock”" means the rules last saved under that name behind a password. A tampered draft cannot be applied; saving it is a prompt of its own that says how many rules it adds and how many of them allow; rules sent around the store get the prompt that says they are not a saved preset.

### Migration
- Nothing moves into the store without a password: copying the files of the home directory would bless whatever they hold at that moment. With a helper that has the store, every preset the user has is a draft of a preset not saved yet. The app lists them as such and Save takes each in, with the prompt counting all its rules as added; Save All is one prompt per preset.
- When the helper returns another id than the draft's (the id is taken in the store), the app moves the `active-preset` key to it. The active preset stays active through the save when its rules equal the live policy.
- Going back to an app without the store shows only the drafts left; Export reads a saved preset out through the helper first.

### Packaging
- No new binary, bus name or service. The polkit file (`packaging/helper/dev.marcosfarias.UsbguardGui.policy`) gains the five actions and the changed `apply` message; the bus configuration is unchanged.
- The unit gains `StateDirectory=usbguard-gui` and `StateDirectoryMode=0700`; `ProtectSystem=strict`, `ProtectHome=yes` and the empty capability set stay, since root owns the directory and needs no capability to write its own files. Started by the bus without systemd, the helper makes the directory itself with the same owner and mode.
- The packages ship no file under `/var/lib` and no install script: the directory appears on the first write. Removing the package leaves the presets, as it leaves the user's files.
- SELinux: no policy module. The helper has no domain of its own today (a unit run from `/usr/libexec` is `unconfined_service_t` under Fedora's targeted policy) and a new directory under `/var/lib` takes `var_lib_t`; the daemon (`usbguard_t`) never reads the store. This comes from the policy's defaults and is not tried: the change that implements the store tries the Fedora package on a host in enforcing mode and records a fix in a new ADR if one is needed. AppArmor ships no profile for the helper either.
- Flatpak: no new permission. `--system-talk-name=dev.marcosfarias.UsbguardGui.Helper1` already carries every call; the sandbox never sees `/var/lib`. A Flatpak-only install has no helper and so no store.

## Consequences
- Code in the user's session can no longer change what a preset name stands for, nor get a prompt that names a preset for other rules. It can still ask for a prompt (save, apply, rules that are not a preset) and the user can still type the password without reading it; what the prompt says is then true.
- The check that does not pass through the session is a name and four numbers, not the rules. A process that changes the draft just before the user saves it is caught only if the user notices the counts.
- Saving costs a password prompt, which it did not; edits gather in the draft so that it is one prompt per save, not per rule. Editing a preset and applying it is two prompts (save, then apply). Allow always leaves the active preset with unsaved changes until the user saves it.
- The helper holds files and state now, and parses TOML as root, though only files root wrote; what the session sends is still only rule text and a name. ADR 0007's "no state, no files" no longer holds.
- Presets are shared by the users of the machine and readable by any active session; a second administrator's save replaces the first's, the last one winning.
- A preset can no longer be copied or backed up as a file of the home directory; Export is the way out.
- The glossary gains Draft and Save, and Preset, Apply, Helper and Password prompt change, with the implementation.

## Alternatives
- A password prompt in the app before applying: the app is a process of the session; the file is changed without it (#30).
- Signing the home files with a key the helper keeps: the same root state and the same prompt to sign, with files that can still be deleted or rolled back to an older signed copy.
- Keeping presets in the home directory and showing a digest in the prompt: the user would have to compare a digest with one drawn by the session.
- Putting the whole diff in the prompt: the agents show one message; a long one is cut or unreadable, and it differs per desktop.
- Saving without a password and prompting only on apply: the store would hold whatever the session last wrote, which is today's hole in another directory.
- Saving the live policy into a preset without a password (it was approved once already): any process could overwrite the strict "Travel" with the live "Home", changing what the name stands for.
- One call and one prompt for save and apply: one fewer prompt for edit-then-apply, at the price of a message with two sets of counts and a sixth action. It can be added by a later record if two prompts prove too many.
- A store per user (`presets/<uid>/`): keeps one user's presets from another, but the policy is shared anyway, and the helper would map callers to directories and outlive deleted and reused uids.
- `/etc/usbguard-gui`: that is for what an administrator writes by hand; these files are written by a program.
- World-readable files the app reads directly: leaks serial numbers to every local user, and the Flatpak would need a filesystem permission.
- A second helper for presets: two root services to ship and secure; #30 asks to extend the one there is.
