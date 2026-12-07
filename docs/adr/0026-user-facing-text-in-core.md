# 0026: User-facing text in the shared crates, one gettext catalog translated once

Status: accepted, 2026-12-02. Supersedes [ADR 0006](0006-translations-with-ki18n.md). Amends [ADR 0008](0008-desktop-integration.md) (the words of the tray and the notifications are no longer written in QML). Builds on [ADR 0024](0024-frontend-boundary-and-identity.md).

## Context
[ADR 0006](0006-translations-with-ki18n.md) put every sentence the user reads in QML and translated it with ki18n, a KDE Frameworks library: about 750 `i18n*` calls, with the shared code handing out keys ("denied", "nameTaken") that the QML turns into words, and `po/usbguard-gui.pot` extracted from the QML alone. A second frontend ([ADR 0024](0024-frontend-boundary-and-identity.md)) would have to write, and translators translate, every sentence again: what each error and outcome means, the names of device kinds and states (one function exists five times in the QML), the lock-out warnings, which are security text and must not differ between frontends, the tray menu and the notifications, which have no page at all, and the page titles, labels and help text, which say the same thing in every frontend (#238). The glossary wants its words the same everywhere.

The KDE and GNOME guidelines differ in the form of the same words: the mnemonic mark (`&` in Qt, `_` in GTK), where a label takes a colon, which roles are capitalized as a title.

## Decision
### Where text lives
- All user-facing text lives in the shared crates, in the text module of the session crate ([ADR 0024](0024-frontend-boundary-and-identity.md)), and is translated once: errors and outcomes, state and kind names, warnings, the tray menu, notifications, page titles, labels, descriptions, button labels, placeholder and help text. The Helper shows no text and links no reader; the messages of its polkit actions stay in its policy file.
- A frontend keeps only text that is specific to its toolkit or layout. Each such string is on an allowlist with its reason, beside the check, and is a message like any other: declared in the frontend's Rust with the same constructor, extracted into the same template, read through the same reader. No QML, Blueprint or `.ui` file holds a translatable string. Text the toolkit brings itself (standard buttons, its About page's own labels) is the toolkit's.
- A difference of form between the guidelines is never a reason for a message of a frontend's own.

### The catalog
- gettext, one domain, `usbguard-gui`: one `po/usbguard-gui.pot`, one `po/<lang>.po` per language, compiled with `msgfmt` when a package is built.
- Every message has a translator context (`msgctxt`): its role, and what the words stand for where they are ambiguous, so "Block" the button and "Block" the rule target can differ in a language that needs it. The words are the glossary's.
- Plurals are gettext's (`msgid_plural`, the catalog's `Plural-Forms`). A sentence with a count or a name is one message, never put together from parts in a frontend.
- **Named placeholders**: `{device}`, `{count}`, never `%1`; a literal brace is doubled. The shared code fills them, after translation, from the typed values it has; a filled value is inserted as it is and never read again for placeholders. A translation may use only the message's names and must keep each of them, except that a plural form may leave `{count}` out.
- Text is plain: no markup in a message. A device's own name goes into a placeholder cleaned and cut as for the list ([ADR 0008](0008-desktop-integration.md)), and a frontend shows every message as plain text, so a device cannot inject markup.

### How a frontend asks for text
- A message is addressed by a typed id: a variant of one enum of the text module, its values as fields. Showing it gives the finished string with its role and, where it has one, the position of its mnemonic. There is no lookup by a free string.
- Results the session hands a frontend carry their messages finished (an error, an outcome, a device kind, a lock-out warning, a menu item, a notification). For the fixed text of a page the frontend names the variant: the KDE bridge exposes the messages without values as properties of one object generated from the enum, so `qmllint` fails on a name that does not exist; a message with values is made through a typed call.
- String keys stay only where a frontend decides something by them that is not words: an icon, a colour, which dialog. They are the frontend's own, made at its edge from the enums the shared crates hand out (the KDE frontend's `crates/frontend-kde/src/keys.rs`, for the QML), and not the shared crates'.

### Roles and the frontend's adapter
- Each message has a semantic role: window or page title, heading, button, menu item, form label, option (a checkbox or a switch), placeholder, tooltip, notification title, or sentence (a description, a status, an error, a body).
- **Mnemonic.** A message whose role takes one marks it in the text with `_` before the letter, and the translator moves it to a letter of their own; `msgfmt --check-accelerators=_` holds that a translation keeps it. The reader strips the mark and reports the position. In any other role `_` is a plain character.
- **The adapter.** A small adapter in each frontend turns a shown message into its toolkit's form by the role alone: it writes the mnemonic mark (`&` in Qt, `_` in GTK, with a literal one escaped), adds the ellipsis to an action that asks for more before it acts, adds the trailing colon where its guidelines put one on a form label, and applies the capitalization its guidelines ask of that role. The KDE adapter comes with #238, the GNOME one with #229.
- The colon and the ellipsis are themselves messages with one placeholder, so a language sets its own spacing and mark. Messages are written in sentence capitalization, with the glossary's terms as the glossary writes them; an adapter gives title capitalization to the untranslated English only, through one function of the text module, and shows a translation as the translator wrote it for that role.

### Locale and where the catalog is found
- The shared code picks the languages once, at start-up, from the environment in gettext's order (`LANGUAGE`, then `LC_ALL`, `LC_MESSAGES`, `LANG`), with a regional language falling back to its base and then to the English of the message. The toolkit reads the same environment for its own stock text, so a window is in one language. The language does not change while the app runs.
- The catalog is `locale/<lang>/LC_MESSAGES/usbguard-gui.mo` under the first directory of `XDG_DATA_DIRS` that has it (`/usr/local/share` and `/usr/share` when the variable is unset). Natively that is `/usr/share/locale`, installed once by the package `usbguard-gui-common`, which both frontend packages depend on; each Flatpak bundles its own copy under `/app/share/locale` ([ADR 0024](0024-frontend-boundary-and-identity.md)).
- **The reader** has to read that file from a directory the shared code names, evaluate `Plural-Forms`, know `msgctxt`, work in both Flatpaks and in a native package with no toolkit, pass `deny.toml` (the licences it allows, no unmaintained crate) and stay out of the Helper's dependency tree. The crate, gettext-rs on the C library's own gettext or a reader of `.mo` files in Rust, is chosen and scored in #238 with the criteria of #214; nothing above depends on which.

### Extraction and the check
- `scripts/i18n/extract.sh` extracts from Rust with `xgettext --language=Rust`, which the box's gettext has, with the text module's constructors as keywords, over the session crate and each frontend's allowlisted messages. The template has no creation date and is merged into every `po/<lang>.po`, as before.
- `scripts/check/i18n.sh` moves with the text. For the catalog it fails while the committed template is not what extraction gives, on a message without a context, on a translation whose placeholders are not the message's or that lost its mnemonic, and on a glossary term spelled otherwise than `docs/glossary.md` spells it. For the shared code the compiler holds the rest: text a frontend shows has a type only the text module can make. For a frontend it fails on a string literal or a translation call in a user-visible property of a QML, Blueprint or `.ui` file, and on a message of the frontend's own that is not on the allowlist (#242, #229).
- A pseudo-translation made from the template by a script under `scripts/i18n`, never shipped, is what the tests and the "done when" of #238, #242 and #229 look for on screen.

### While the KDE pages move
The text moves in steps: #238 the mechanism and what the shared code already has a typed value for, #239 the tray menu and the notifications with their rules, #242 the pages. Until the last page has moved, the KDE frontend shows text from two places, the catalog and ki18n.
- **One set of `po/` files.** `extract.sh` runs both extractions, Rust and the QML with the ki18n keywords, into the one `po/usbguard-gui.pot`; one `.mo` per language holds both. ki18n keeps the domain `usbguard-gui` and finds the same file, since it also looks under `locale` in the XDG data directories. A message that moved is deleted from the QML in the same change, so nothing is in the template twice under two contexts for long.
- **One locale.** The shared code picks the languages; the KDE frontend's `localization.cpp` hands that list to ki18n (`KLocalizedString::setLanguages`) before the QML loads, so ki18n does not consult its own sources and a window is never half in one language.
- The QML half of `scripts/check/i18n.sh` stays as it is until #242 turns it round in its last pull request. Then ki18n goes: `localization.cpp`, the KF6 I18n paths in `build.rs`, and the ki18n packages in `scripts/package/deps.sh`, the Flatpak manifest and the CI image.
- There are no translators yet, so no translation is carried over.

## Consequences
- A sentence is written and translated once and reads the same in every frontend; the lock-out warnings and the notification rules cannot drift apart.
- A new string is a variant in the text module and a run of `extract.sh`; forgetting the run fails CI. A frontend cannot show words of its own without a line on the allowlist.
- KDE's translation tooling (KUIT markup, ki18n's contexts, KDE's per-app language override) is gone from the app; a translator sees gettext contexts and brace placeholders.
- Title capitalization by rule exists for English only; a language whose guidelines ask a form the translator cannot express by role would need a second message, which this record does not add.
- The packages need `msgfmt` at build time. The catalog must match the binary's messages, which is why a frontend package depends on the same version of `usbguard-gui-common`.
- [ADR 0008](0008-desktop-integration.md)'s `Look`, `MenuItem` and `Note` JSON from QML goes with #239: the session writes the words.
- `AGENTS.md` and the glossary say where text lives with the implementation (#238).

## Alternatives
- Keep ki18n and let each frontend translate its own text: every sentence written and translated per frontend, and security text that can differ.
- ki18n from the shared code: a KDE Frameworks and Qt dependency in crates that must build with no toolkit.
- Fluent: named placeholders and plurals of its own, but another format beside the gettext tools every translation platform and both desktops' translators use, and no `.mo` a frontend's toolkit could also read during the move.
- Keys in the shared code and a catalog per frontend: one template fewer to extract from Rust, and exactly the duplication this record removes.
- Positional placeholders (`%1`): a translator reorders them blind, and a check cannot tell a dropped one from a renamed one.
- A message per guideline (one with `&`, one with `_`, one in title case): twice the catalog for a difference a role and an adapter express.
- Frontend text in QML or Blueprint with a second extraction kept forever: two places for text, and no check that a string there is toolkit-specific.
- Changing the language while the app runs: every shown string would have to be made again, for a setting people change once.
