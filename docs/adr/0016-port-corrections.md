# 0016: Port corrections in their own file, as named layouts keyed by port id

Status: accepted, 2026-12-02.

## Context
Firmware location data is often missing or wrong (#19): the user moves a port to a side, puts it in order, names it or hides an internal one, and the change has to outlive restarts, including ones that renumber the buses. [ADR 0009](0009-settings-and-state.md) keeps settings in `settings.toml`, held by the Settings page's object, which writes the whole document on each change; [ADR 0013](0013-ports-from-sysfs.md) gives each port an id that does not depend on bus numbers. A laptop alone and the same laptop on a dock want different corrections (#20).

## Decision
- Corrections live in `ports.toml` next to `settings.toml` in the app's config directory, read and written by `core::store` like the other files (a `version`, atomic writes, a file this version cannot use reported and left alone). Its own file, so the object that holds the ports and the Settings page never write back each other's old values, and a user can delete it alone to undo every correction.
- A correction is keyed by `PortId`, never by a `via-port` name or a sysfs path. A correction that changes nothing is not kept; one for a port the computer no longer has stays for when it comes back.
- The file holds a list of named layouts and the index of the active one. Until #20 adds switching there is one, made on the first correction; the file needs no new version when #20 comes.
- A corrected side places any port, internal ones too; a hidden port leaves the outline and the Ports group and stays in the tree. **Reset to Firmware** removes one port's correction or all of the active layout's.

## Consequences
- Corrections are per user and per computer in practice (the id holds the controller's PCI path); copying the file to another computer does nothing harmful, the ids just match nothing.
- A user name for a port is stored as typed and made safe to show when it is set.

## Alternatives
- A `[ports]` table in `settings.toml`: two objects holding the same file would overwrite each other's changes.
- Key by `via-port`: breaks on renumbering.
- One flat set of corrections now, layouts later: needs a migration of the file in #20.
