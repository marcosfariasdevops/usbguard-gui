# Frontends

A frontend is the toolkit's side of the app: windows, pages, dialogs, bindings and its toolkit's style. Everything else is in the shared crates ([ADR 0024](adr/0024-frontend-boundary-and-identity.md)): `crates/core` (what the Helper also links) and `crates/session` (what only a frontend needs). This is the contract between them; `scripts/check/boundary.sh` holds it in CI.

| Crate | Package | What |
|---|---|---|
| `crates/frontend-kde` | `usbguard-gui-kde` | The KDE app: CXX-Qt bridges, the Kirigami QML in `qml/`, `main` |
| `crates/frontend-gnome` | `usbguard-gui-gnome` | The GNOME app: gtk4-rs and libadwaita-rs, the Blueprint files in `ui/`, `main` ([ADR 0030](adr/0030-gnome-frontend-stack.md)); not packaged yet |
| `crates/frontend-headless` | `usbguard-gui-headless` | A frontend with no toolkit for the tests; never packaged |

## What a frontend provides
- **Its identity**: a `usbguard_gui_session::Identity`, its app id, its binary (named like its package, `usbguard-gui-<frontend>`, which autostart starts) and the name of its XDG directories. Each frontend is its own desktop application with its own app id, desktop file, metainfo, icon, binary, Flatpak manifest and directories ([ADR 0024](adr/0024-frontend-boundary-and-identity.md)).
- **Start-up**: its `main` calls `start_up` with the identity and the desktop's parts before it creates its application, and exits with the code it answers when it does not say run.
- **A way to run a closure on its UI thread**: the `ui` argument of `Session::start` (Qt's queued call in the KDE frontend, a channel in the headless one). Every event reaches the frontend's handler through it.
- **The desktop's parts** it has, behind the seam (`usbguard_gui_session::desktop`): status icon, notifications, screen lock, autostart, single instance, background name. `desktop::system` is the default one, the zbus code the KDE frontend uses; a part left `None` is not there. `Desktop::words` is its adapter, which writes a message the way its guidelines want each role ([ADR 0026](adr/0026-user-facing-text-in-core.md)).
- **What happens to its window**, reported to the session: shown or hidden (`window_shown`), closed (`window_closed`), focused (`window_active`), Quit chosen and confirmed (`quit`, `quit_confirmed`).
- **The user's commands**, as calls on `Session`: allow, block, allow always, protect, lock, pause, apply a preset, save a draft, correct a port, change a setting. A chosen file reaches the session as a path. After the first run's policy is generated, the frontend calls `Session::retry` (as `GeneratePolicyPage.qml` does) to list the rules again and leave the guide.

## What a frontend gets
- Typed `Event`s on its UI thread: the connection state, device and rule rows with their changes, the protection state with the time Paused has left, the ports, the activity, the presets and the active preset, the first-run page, the settings, the outcome of each request, and `Event::Window` with an `Order` that says what to do with the window or the app (show, hide, raise with a token, ask to confirm Quit, quit with a code, show a device, say something in passing). The frontend obeys the order; the rules behind it are the session's.
- Messages finished, from the one catalog, for every result. A time is a value; how a date or a clock time reads is the frontend's.
- Answers to what a page asks of plain values, decided in core and the session and never in a bridge or a page: what may be ticked in the first run's list (`first_run::Selection`), what the layout dialog does (`PortCorrection::from_layout_form`), what a port is drawn as (`Outline` and its `Entry`), which preset can be applied and why not (`Presets::apply_offer`), what Save changes (`save_review`), how a text or a rule typed is judged (`editor::text_problem`, `rule_problem`), and the words that depend on such a choice (`Message::port_accessible`, `template_sentence`, `apply_hint` and `text::port_text`). A frontend turns them into its widgets and holds only what its toolkit needs, such as which dialog is open and what is ticked in it.
- The daemon's names it needs (`DeviceHandle`, `DeviceTarget`, `RuleId`, `RuleLine`, `Error`) re-exported by `usbguard_gui_session`. Plain data types and text from `usbguard_gui_core` (rows, outlines, rules, `text`) are fine to use.

## What a frontend does not do
It parses nothing, decides nothing about the policy, makes no D-Bus call, starts no thread, runs no executor and reads or writes no file of the user's: those are the session's. `scripts/check/boundary.sh` fails when:
- a frontend crate (`crates/frontend-*`) lists `zbus`, `zvariant`, a `futures` crate, `tokio` or an `async-` crate among its dependencies;
- its sources (`src/`, Rust and C++) name zbus or `QDBus`, `usbguard_gui_core::daemon`, a thread (`thread::`, `QThread`, `QtConcurrent`), an executor (`futures_executor`, `block_on`) or a user file (`std::fs`, `File::open`, the `XDG_*_HOME` variables, `Dirs::`, `QStandardPaths`, `QFile`, `QSettings`);
- core, the session, the Helper or the headless frontend have a toolkit crate (`cxx-qt*`, `qt*`, `gtk*`, `gdk*`, `libadwaita*`, `relm4*`) anywhere in their dependency tree;
- the Helper depends on a workspace crate other than core, or its tree holds core's `catalog` feature or a gettext crate.

What a frontend needs and the session lacks is a gap in the shared code: add it there, and to the headless scenario.

## The text a frontend may own
Only text specific to its toolkit or its layout, each string on the allowlist below with its reason, declared in the frontend's Rust with the text module's constructors and extracted into the same template ([ADR 0026](adr/0026-user-facing-text-in-core.md)). Text the toolkit brings itself (standard buttons, its About page's own labels) is the toolkit's.

The allowlist is a table here, one row per message: the frontend, the message's words in backticks, and why it is the frontend's. `scripts/check/i18n.sh` fails on a message of a frontend's own (a `tr` or `trn` under `crates/frontend-*/src`) that has no row, and on a row no frontend has. It is empty: every word the KDE pages show is the shared code's.

| Frontend | Message | Why |
|---|---|---|

The QML holds no words. `scripts/check/i18n.sh` fails on a translation call (`i18n*`, `xi18n*`, `qsTr`), on a string literal that reaches a user-visible property (`text`, `title`, `placeholderText`, `ToolTip.text`, `Accessible.name` and the others it lists), and on any string literal in the QML that reads like words (two words in a row); keys, icon names, separators and markup pass. Qt's and Kirigami's own text (standard buttons, the About page's labels) is theirs.

## The pages' words
The words of the pages, the window and its dialogs are messages of `crates/core/src/text/message/pages`, one file per page group, so work on one group's pages touches no other group's files: `app` (the window in `Main.qml`, the banners, `CommandBox.qml`, `BroadRules.qml`, and words more than one group uses), `devices` (Devices, Rules, Activity), `presets` (Presets and a preset's rules and text), `ports_settings` (Ports, Settings) and `guide` (the first-run and setup pages, an interrupted change). Every group is registered already.
- A message without values is a line of the group's `fixed!` block. The KDE frontend shows it as a constant property of the QML singleton `Words`, named after the group and the variant (`app::Fixed::Quit` is `Words.appQuit`), so `qmllint` fails on a name that does not exist. `crates/frontend-kde/src/words.rs` is generated from the enum: a test in `crates/frontend-kde/src/words_bridge.rs` fails while it is out of date, and `sh scripts/i18n/extract.sh` writes it again (through `scripts/i18n/words.sh`).
- A message with values is a variant of the group's `Page` enum, its values as fields. The KDE frontend makes it through a typed call on the group's singleton (`AppText`, `DevicesText`, `PresetsText`, `PortsSettingsText`, `GuideText`, in `crates/frontend-kde/src/page_<group>.rs`).
- An action that asks for more before it acts is marked with `Entry::asks` and carries no ellipsis in its words; the adapter adds the language's.
- After a change, `sh scripts/i18n/extract.sh`.

## The headless frontend
`crates/frontend-headless` is the smallest thing that does what a frontend must: a channel for the UI thread, a window that is shown or hidden as the session orders, and what happens to it reported back. `crates/frontend-headless/tests/scenario/` drives the session against the fake daemon, the fake Helper, a Helper store in memory and the fake desktop (the session's `fake` feature): connecting, a device plugged in and blocked with its notification, Allow, a preset applied, Paused, the window closed while a status icon is shown, and Quit (`main.rs`), and, one module each, the ports (corrections, layouts, rule templates in the active preset), the rule editor, the presets with the Helper (Draft, Save with its diff, Save All, Discard) and without it (no store), the first run and the Settings. It runs in `cargo test --workspace`. A new frontend copies it first.

## Adding a frontend
1. A crate `crates/frontend-<name>` (the workspace takes every crate under `crates`), its package `usbguard-gui-<name>`, depending on `usbguard-gui-session`, `usbguard-gui-core` and its toolkit; its own identity and adapter.
2. What the session lacks goes into the session, with a step in the headless scenario.
3. Its sources are under `src/`, where `scripts/check/boundary.sh`, `scripts/check/i18n.sh` and `scripts/i18n/extract.sh` find them (`crates/frontend-*/src`); QML anywhere under `crates` is formatted and linted by `scripts/check/rust.sh`.
4. Its name in `frontends` of `.standard.toml`, the list of every frontend, each with a crate and a CI job (the scripts read it through `scripts/frontends.sh`). Once it has its packaging it is packaged: its name in `PACKAGED_FRONTENDS` of `packaging/package.env` (a subset of the first list, `scripts/frontends.sh --packaged`, which every packaging and release script reads) and there its `<NAME>_APP_ID` and `<NAME>_SUMMARY`, and the files named by the app id: `packaging/<app id>.desktop` (starting `usbguard-gui-<name>`), `.metainfo.xml` and `.svg`, and the Flatpak manifest `packaging/flatpak/<app id>.yml` on its toolkit's runtime, which builds `-p usbguard-gui-<name>` and bundles the catalog (`scripts/package/catalog.sh /app/share/locale`). Core's `about_equals_the_packaging` test and `scripts/check/packaging.sh` check every packaged frontend; the frontend's own test checks its `Identity` against `package.env`.
5. Its distro packages: its build and runtime dependencies in `scripts/package/deps.sh` (a line per format in each case). Then `sh scripts/package/run.sh <target> [arch] <name>` and `smoke.sh` build and try it with the shared `usbguard-gui-helper` and `usbguard-gui-common`; `scripts/release/sbom.sh` writes its SBOM from that list.
6. CI ([`docs/testing.md`](testing.md#ci)): a stage `FROM base` in `.forgejo/ci.Containerfile` with its toolkit (and the toolkit in the `box` stage), and a job in `.forgejo/workflows/ci.yml` and `.github/workflows/ci.yml` that runs `scripts/check/rust.sh <name>` in that image after `scripts/ci/changes.sh check <name>`. Once packaged: an entry in the matrix of `package-build` and of `package-try` (with their images, both built by `scripts/package/ci-image.sh <name>`), a `check-<name>` job and the entries per target in `.forgejo/workflows/release.yml` (build, try, flatpak, and the upload's target list), and nothing in `release-foreign.yml`, whose matrix `scripts/release/foreign-matrix.sh` makes from the packaged list. A workflow cannot read the lists, so `scripts/check/scripts.sh` fails when the `rust.sh` and `changes.sh check` calls of the CI workflows name other frontends than `.standard.toml`, or the package matrices and `release.yml` other than the packaged ones.
