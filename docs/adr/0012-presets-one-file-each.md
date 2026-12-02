# 0012: Presets as one TOML file each in the data directory

Status: accepted, 2026-12-01; amended by [ADR 0020](0020-presets-in-a-root-owned-store.md): where the helper has the store, this file is a draft of a saved preset; amended by [ADR 0021](0021-disabled-rules-in-presets.md): version 2 of the file, disabled rules; amended by [ADR 0024](0024-frontend-boundary-and-identity.md): the data directory is the frontend's own; amended by [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md): the active preset is the Helper's, and without the Helper none is shown.

## Context
A preset ([glossary](../glossary.md)) is a named, complete rule set the user keeps for one place or one use (#22). [ADR 0009](0009-settings-and-state.md) put presets under `$XDG_DATA_HOME/usbguard-gui` but left the layout open. Presets are the user's own work, so a file that cannot be read must be reported and never lost, and the rules in them are USBGuard's language, which the app does not fully model: a clause a newer USBGuard adds must survive a save.

## Decision
- A preset is the file `$XDG_DATA_HOME/usbguard-gui/presets/<id>.toml` (else `~/.local/share/...`; in the Flatpak the variable points under `~/.var/app/dev.marcosfarias.UsbguardGui`, with no permission). Keys: `version` (1 now, as ADR 0009), `name`, and `rules`, the text of a rule file.
- The `rules` text is read through the rule parser (`core::rule::Document`): rules are written in canonical form, and comments, blank lines and lines the parser does not understand are kept as they were. Such a line is shown, counted and never dropped.
- The id is the file's name, made from the name when the preset is made (ASCII letters and digits, hyphens, a number after it when taken) and never changed: renaming rewrites the file's `name` and nothing else, so what refers to a preset (the active one, #23) keeps working. Names are unique without regard to case, at most 100 characters, with no control characters.
- A file that cannot be read, is not TOML, lacks `version`, `name` or `rules`, has an unusable name or a newer `version` is listed as damaged with the reason and its path. It is never read as an empty preset, rewritten, renamed or deleted by the app, and its id stays taken so no new preset lands on its path. Other files in the directory (a temporary file, notes) are ignored; a key this version does not know is ignored. Every write goes to a temporary file that is flushed and renamed over the old one ([ADR 0009](0009-settings-and-state.md)).
- A preset generated from the connected devices holds one allow rule per device that is allowed now, written the way the first-run policy is (`core::policy`), equal rules once. A device that is blocked or rejected gets no rule: the user has not approved it, and a preset must not do that for them. Hubs and other devices that are allowed are included, so applying the preset leaves the computer working as it is.
- Applying a preset (#23) makes the live policy exactly its rules. The daemon lists the rules of every file in its rule folder (`RuleFolder`, `/etc/usbguard/rules.d`) together with `RuleFile`, appends to the last file it read, and D-Bus does not say which file a rule is in. So a preset is complete: applying it removes the rules an administrator put in `rules.d` and writes every rule to the last file. The diff shown before applying lists each removal, and says so. The active preset is the optional `active-preset` key of the state file ([ADR 0009](0009-settings-and-state.md)), the preset's id; a preset that is deleted or damaged clears it.
- The files are plain user-writable text: editing one needs no password, and a preset says nothing to the daemon until it is applied (#23). Making them tamper-proof is #30.

## Consequences
- One damaged file hides nothing else; the user can open it, fix it or delete it, and the app tells them where it is.
- A preset can be copied between machines or backed up with its file.
- Many files instead of one: listing reads the directory each time the app starts, which is cheap for the tens of presets a person keeps.

## Alternatives
- One `presets.toml` with a table per preset: one damaged table would either block the whole file or be dropped when the file is written again, the "silently overwritten" #22 rules out.
- Rules as TOML tables, one per clause: unknown clauses could not survive without the app modelling every one.
- The id as a random number: files that read as nothing in a file manager, with no gain.
