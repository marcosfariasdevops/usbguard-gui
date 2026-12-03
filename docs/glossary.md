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
| **Protected** | The daemon runs with its baseline, normally `InsertedDevicePolicy=apply-policy` and `ImplicitPolicyTarget=block`: the policy decides, and a device it does not know is blocked. The baseline is the values the **Helper**'s hold goes back to while Paused or the screen lock's Locked is on, else the values the app found when it reached the daemon. A Paused whose end failed is never shown as Protected. | Secure, Safe, Armed, On, Enabled |
| **Locked** | `InsertedDevicePolicy=block`: every device plugged in from now on is blocked, whatever the policy says. Devices already connected keep working. It says nothing about the screen lock. | Lockdown, Strict, Unplugged; "Locked" for the screen (write "screen lock" or "screen is locked") |
| **Paused** | `ImplicitPolicyTarget=allow`: a device no rule matches is allowed when plugged in. Explicit block rules still apply and devices already blocked stay blocked. It lasts 5, 15 or 60 minutes and always ends on its own: the **Helper** keeps its deadline (in `/run/usbguard-gui`, with a systemd timer) and ends it then, whether or not the app runs, and a restart ends it too. Quitting the app does not end it. Only with the Helper on a system with systemd; without, Paused is not offered, and an allowing state the Helper did not make is Custom. | Disabled, Off, Unprotected, Snoozed, Open |
| **Custom** | Any other combination of the two parameters, for example an administrator's baseline that allows unknown devices. Never shown as Protected. | Unknown, Other, Modified |
| **Not connected** | The app cannot reach `org.usbguard1` on the system bus: the USBGuard service is not running or `usbguard-dbus` is not installed. The app does not know the state, so it shows none of the four above. | Offline, Disconnected, Stopped |

## What the policy is made of

| Term | Means | Avoid |
|---|---|---|
| **Device** | A USB device as the daemon lists it: an ID (vendor and product), a name, a serial number (often empty), a hash, its interfaces and the port it is in. Built-in keyboards and touchpads, and Bluetooth input, are not USB devices and never appear. A device is **allowed**, **blocked** or **rejected** at any moment. | Peripheral, Gadget, Stick, Hardware |
| **Rule** | One line of the policy: a target (allow, block or reject) and the attributes a device must have to match it (ID, name, serial, hash, port, interfaces, conditions). A rule with no attribute matches every device. The first rule that matches a device decides it. | Entry, Filter, Exception |
| **Policy** | The ordered list of rules the daemon holds now (the live policy), and so what it does with a device it has seen before. | Ruleset, Config, Whitelist, Profile |
| **Default for unknown devices** | The target for a device no rule matches: the daemon's `ImplicitPolicyTarget`, block unless changed. In Paused it is allow. | Implicit target, Fallback, Default rule |
| **Preset** | A named, complete set of rules the app keeps for one user, such as "Home dock" or "Travel". Only one is active at a time (the **active preset**); **Apply** moves the live policy to it. The active preset shows **modified** when the live policy no longer equals it. Allow always also adds its rule to the active preset, but only while it is not modified. Its rules are added, changed, moved and deleted one at a time in its list, in the order the first match wins; that saves the preset and writes nothing to USBGuard until it is applied. A preset is not the policy: the daemon knows nothing of presets. Its name has at most 100 characters and is written as a password prompt shows it: single spaces between words, no invisible or direction characters, no double quotes or parentheses, and no other preset's name in another case ([ADR 0022](adr/0022-preset-names-and-draft-provenance.md)). With the **Helper** installed the presets are kept by it, where only a password changes them ([ADR 0020](adr/0020-presets-in-a-root-owned-store.md)): every edit goes into a **Draft** until **Save**, and Apply always takes the saved copy. Without it the presets are files in the user's home folder, and the Presets page says they are not protected against other programs the user runs. | Profile, Template, Scheme, Mode |
| **Draft** | A preset's changes that are not saved yet, kept in the user's home folder: an edit, an import, a preset generated from the connected devices, the rule Allow always adds, or a preset the helper does not hold at all. The Presets page shows "Unsaved changes" on a saved preset with a draft and "Not saved yet" on a preset that is only a draft. A file is a saved preset's draft only when the app made it from the saved copy; any other file is a preset never saved ([ADR 0022](adr/0022-preset-names-and-draft-provenance.md)). After Allow always adds its rule to the active preset's draft, the preset shows **Modified** until it is saved. A draft is never applied; **Discard Changes** goes back to the saved copy. Only with the helper; without it there are no drafts. | Working copy, Pending changes, Unsaved preset, Temp |
| **Save** | Put a draft into the helper's store: the app first shows the rules added, removed and moved against the saved copy, then one password prompt names the preset (a new one as "the new USB preset") and counts the rules it adds, of which how many allow, removes and moves. Then the draft is gone and the preset shows as saved. **Save All** saves every draft, one prompt each. Not **Save into preset**, which copies the live policy into a preset. | Commit, Store, Publish, Sync |
| **Disabled rule** | A rule the user disabled in the preset's list with the switch **Enabled**: it stays in the preset, in its place, and is not applied. It counts for nothing that decides the policy (the apply review, the lock-out warning, **Modified**), and the Presets page counts it apart ("2 rules disabled"). In **Rule text** and in an **Export** it is the comment `# off: ` and the rule; an **Import** reads it back as disabled. It is about one rule, never about protection ([Paused](#protection-states) is not "disabled"). The `# off: ` marker in rule text is the one place the word "off" appears; the UI and the docs say disabled and enabled. | Off, Muted, Commented out, Inactive, Skipped |
| **Rule text** | A preset written out in USBGuard's rule language, as a rule file holds it: one rule per line, with its comments and blank lines. **Edit as Text** opens it, the advanced view beside the preset's list of rules. Text with a line that is not a rule, a NUL, or more than 1 MiB or 10 000 rules is not saved, and the message names the line, column and word where it fails. A clause the list does not describe (a condition, a label) stays in the text through edits in either view, and a **Disabled rule** shows as a `# off: ` comment and is read back as one. | Raw text, Source, Code, Advanced mode, Script |
| **Import** | Make a new preset from a USBGuard rule file the user picks: named after the file (with a number when the name is taken), never applied. A file over 1 MiB or 10 000 rules, that is not a regular file, not UTF-8 text, or has a line that is not a rule is refused, and the message names the line, column and word. Applying it later shows the diff first like any preset. | Load, Open, Restore, Install |
| **Broad rule** | A rule that can let in more than the one device the user has in mind, which the app highlights (a warning icon and the reason, never colour alone) in the **Apply** review (every broad rule of the preset, those the policy already has marked as such) and after an **Import**, and counts on the Presets page. Only an allow rule is broad: one with no attribute that selects a device ("bare"), one that selects by interface alone, one that names neither a vendor (`id`) nor a `hash`, or one with an `if` condition. An `id` or `hash` in a `none-of` list names what is left out, so it does not count as naming. A rule with the target `match` or `device`, which USBGuard cannot apply, is shown the same way whatever else it says. A block or reject rule is never broad, however wide: it only keeps devices out. | Dangerous rule, Risky rule, Wildcard rule, Loose rule |
| **Not reviewed** | What the Presets page shows on a preset made by **Import**, until its first successful **Apply**, whose review is where the user sees what it changes. The app keeps it in its state file by the preset's id ([ADR 0009](adr/0009-settings-and-state.md)), not in the preset, so it is not exported; deleting the preset drops it, and a copy made with Duplicate does not carry it. Editing the preset does not clear it. | Unverified, Untrusted, Pending, Unsafe |
| **Export** | Write a preset to a file the user picks, as a USBGuard rule file (`.conf`, what `rules.d` reads) with its comments. A preset with a line the app does not understand is not exported. Nothing is written to USBGuard. | Save as, Backup, Dump, Share |
| **Apply** | Move the live policy to a preset (with the helper, its saved copy; a draft is not applied): the app shows the rules added, removed and moved first, then writes them through USBGuard (never the rule file) and updates the connected devices, so they follow the preset without a re-plug. One password prompt with the helper, else one per write, counted before it starts ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). Refused while Paused ("End Paused first"); Locked does not stop it. Every live rule the preset lacks is removed, including an administrator's rules in `rules.d` ([ADR 0012](adr/0012-presets-one-file-each.md)). | Load, Activate, Switch to, Restore, Deploy |
| **Active preset** | The saved preset the live policy was last moved to by Apply; none until a preset is applied or the live policy is saved as one, which makes that new preset active. The **Helper** keeps it, in `/var/lib/usbguard-gui/state.toml`, so every user and every USBGuard GUI app sees the same one, and it sets it only to a preset that equals the live policy. An apply left unfinished makes its preset active when the change is finished, and keeps the one before when the old rules are put back. A preset that is deleted is no longer active; one that cannot be read shows as not active. Without the Helper there is no active preset. | Current preset, Selected preset, Enabled preset |
| **Modified** | What the active preset shows when the live policy no longer equals it: its rules, in order, are not the ones USBGuard lists (comments, blank lines and the order a rule's attributes are written in do not count). Another tool changed the rules, a change was made in the app while it was modified, or the preset's own rules were edited and it was not applied since; with the **Helper**, edited, saved and not applied since. Edits not saved yet do not make it Modified: a **Draft** shows "Unsaved changes". | Dirty, Changed, Out of sync, Drifted |
| **Save into preset** | Make a modified active preset hold the live policy's rules, so it is active again. Nothing is written to USBGuard. | Update preset, Overwrite, Sync, Commit |
| **Re-apply preset** | Apply the modified active preset again, so the live policy equals it. | Reset, Revert, Reload |
| **Port** | A physical USB socket on the computer, empty or not, with its USB 2 and USB 3 halves counted as one. A port in a rule is the kernel's name for it (`via-port`, such as `1-2`), which can change when the computer restarts; the app shows the socket and writes the name. | Connector, Slot, Socket, Jack, Interface (an interface is part of a device) |
| **External device** | A device in a port the user can plug into: its connect type is anything but `hardwired`, which the kernel reads from the firmware (a type the app cannot tell counts as external). The first-run policy leaves external devices and storage devices unticked; a root hub is never a choice. | Removable, Outside device |
| **Hub** | A device with ports of its own, such as a dock. Devices in its ports are "behind" it. | Dock (only for the product), Splitter |
| **Built in** | Part of the computer: a root hub, or a device in a port the firmware says is hard-wired (an internal camera, a Bluetooth radio). The Devices page says how each device is connected: built in, plugged into the computer (into one of its own ports, or a hub wired inside it), or behind a hub, named when that hub is listed. | Internal, Integrated, Onboard |
| **Held back** | A device the Apply review lists because Apply leaves it as it is, for one of three reasons: the preset allows it but not the hub it is plugged into (the daemon never reaches it, so a blocked device stays blocked), a condition (`if`) the app cannot evaluate decides it, or the first rule that applies is a `match` or `device` rule, which USBGuard cannot apply. | Skipped, Ignored, Pending, Orphaned |
| **Rule template** | A few rules about one port that the app writes first in the active preset: **Block everything**, **Only devices I list** or **Only a kind of device** (every part of the device must be of the kind), each blocking the rest of the port. Its rules carry a label with the port, so the app finds the template again and offers **Regenerate** when the computer names the port differently. Nothing changes until the preset is applied. | Port rule, Port policy, Port filter |
| **Port layout** | A named set of corrections to the ports, such as "Laptop alone" or "Laptop + dock"; one is active and the user switches by hand. Without one the ports are where the firmware puts them ([ADR 0016](adr/0016-port-corrections.md)). | Profile, Port preset (a preset is a policy), Scheme |
| **Reset to Firmware** | Undo the user's corrections to a port, or to every port: its side, place along the side, name and whether it is hidden come back from what the firmware says ([ADR 0016](adr/0016-port-corrections.md)). Nothing in USBGuard changes. | Restore defaults, Revert, Factory reset |

## The app and its prompts

| Term | Means | Avoid |
|---|---|---|
| **USBGuard** | The software that decides: the service `usbguard-daemon`, which runs without the window. The app is its interface. "USBGuard" alone always means the service. | Daemon, Backend, Firewall, Server |
| **USBGuard GUI** | This app, the window and the tray icon: the name in the window title, the quit dialog, the tray menu, About, the desktop file and the metainfo. It is not the service, so "Quit USBGuard GUI" leaves USBGuard protecting. | USBGuard (for the app), Frontend, Client |
| **Activity** | The app's own record of what happened to devices while it ran, newest first: each device plugged in with what USBGuard decided (allowed, blocked or rejected), and each Allow, Allow always and Block you chose. It keeps the last 500 entries, per user, in the app's state directory, and **Clear** removes them. It is recorded with the window closed too, while the tray runs; it holds a device's name (or ID), port and time. The serial number attribute is never stored, though a device can put anything in its own name. USBGuard's own audit log is not read. | History, Log, Audit log, Events, Recent activity (as the name of the page) |
| **Tray icon** | The app's icon in the panel's system tray. Its shape and text show the protection state; its menu opens the window, changes the state, lists the devices and quits the app. | Systray, Applet, Indicator, Widget |
| **Running in the background** | The app keeps running with its window closed: it shows the tray icon where the desktop has a tray, sends the notifications and tells USBGuard when the screen locks. Quit ends it, and USBGuard keeps protecting. Only one app in a user's session does this, even when more than one USBGuard GUI app is installed ([ADR 0024](adr/0024-frontend-boundary-and-identity.md)); another one started meanwhile shows its window only. | Minimized, Daemon mode, Resident, Service, Background app (as a name for USBGuard) |
| **Helper** | `usbguard-gui-helper`, the small service that turns protection back on without a password prompt ([ADR 0007](adr/0007-protect-helper.md)) and applies a whole rule change behind one password prompt that names it ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). It also keeps the saved presets in `/var/lib/usbguard-gui/presets`, which only it writes ([ADR 0020](adr/0020-presets-in-a-root-owned-store.md)), and the state every USBGuard GUI app shares ([ADR 0025](adr/0025-helper-keeps-paused-and-the-active-preset.md)): Paused, which it starts behind its own password prompt and ends at the deadline, and the active preset. Without the password it can only tighten, read the saved presets and that state, and keep its own books. | Daemon, Backend, Agent |
| **Password prompt** | The system's authentication dialog (polkit). Every change to the policy, and Paused, asks for it, and nothing is cached ([ADR 0004](adr/0004-usbguard-over-dbus.md)). Paused asks through the Helper every time, in a prompt that says how many minutes ([ADR 0025](adr/0025-helper-keeps-paused-and-the-active-preset.md)). With the helper installed a rule change (a preset, an edit, an import) is one prompt, and settling an unfinished change one more; saving, renaming or deleting a saved preset is one prompt each, and the prompt for applying a saved preset names it, while rules that are not a saved preset are said to be so; without it, one prompt per rule written or removed and per device changed, and the app says how many before it starts ([ADR 0015](adr/0015-apply-rules-with-one-prompt.md)). Turning protection back on, ending Paused included, goes through the helper and does not ask ([ADR 0007](adr/0007-protect-helper.md)). | Sudo, Root, Admin login, Privileges |

## In Portuguese (pt_BR)

The words `po/pt_BR.po` uses for the terms above, in KDE's own pt_BR vocabulary where it has one (Permitir, Bloquear, Aplicar, Salvar). A translation writes a term as here and not as under "Avoid". On a button or a menu item the first word only is capitalized, as KDE's Portuguese writes it.

| Term | pt_BR | Avoid |
|---|---|---|
| Allow | Permitir | Autorizar, Liberar, Desbloquear, Habilitar |
| Allow always | Permitir sempre | Sempre permitir, Confiar, Lista branca |
| Block | Bloquear | Negar, Desabilitar, Banir, Lista negra |
| Reject | Rejeitar | Remover, Ejetar, Desconectar |
| Protected | Protegido | Seguro, Ativado |
| Locked | Travado (never "Bloqueado", which is Blocked) | Bloqueado, Trancado, Restrito |
| Paused | Pausado | Desativado, Desligado, Desprotegido |
| Custom | Personalizado | Desconhecido, Outro, Modificado |
| Not connected | Não conectado | Offline, Desconectado, Parado |
| Device | dispositivo | Periférico, Aparelho, Pen drive |
| Rule | regra | Entrada, Filtro |
| Policy | política | Configuração, Perfil |
| Default for unknown devices | Padrão para dispositivos desconhecidos | |
| Preset | predefinição | Perfil, Modelo, Preset |
| Draft | rascunho | Cópia, Temporário |
| Save | Salvar | Gravar |
| Disabled rule | regra desativada | Regra inativa, Regra comentada |
| Rule text | texto das regras | Texto bruto, Código, Script |
| Import | Importar | Carregar, Abrir, Restaurar |
| Broad rule | regra ampla | Regra perigosa, Regra arriscada |
| Not reviewed | Não revisada | Não verificada, Não confiável, Pendente |
| Export | Exportar | Salvar como, Backup |
| Apply | Aplicar | Carregar, Ativar, Restaurar |
| Active preset | predefinição ativa | Predefinição atual, Predefinição selecionada |
| Modified | Modificada | Alterada, Divergente, Fora de sincronia |
| Save into preset | Salvar na predefinição | Atualizar predefinição, Sobrescrever |
| Re-apply preset | Aplicar a predefinição novamente | Redefinir, Reverter, Recarregar |
| Port | porta | Conector, Slot, Entrada |
| External device | dispositivo externo | Removível |
| Hub | hub | Concentrador, Dock |
| Built in | integrado | Interno, Embutido |
| Held back | retido | Ignorado, Pendente, Órfão |
| Rule template | modelo de regras | Regra de porta |
| Port layout | disposição das portas | Perfil, Esquema |
| Reset to Firmware | Restaurar do firmware | Restaurar padrões, Reverter |
| USBGuard | USBGuard | Daemon, Servidor, Firewall |
| USBGuard GUI | USBGuard GUI | Cliente, Frontend |
| Activity | Atividade | Histórico, Registro, Eventos |
| Tray icon | ícone da bandeja | Ícone de notificação, Systray |
| Running in the background | Execução em segundo plano | Minimizado, Modo daemon |
| Helper | auxiliar | Daemon, Agente |
| Password prompt | pedido de senha | Sudo, Login de administrador |
