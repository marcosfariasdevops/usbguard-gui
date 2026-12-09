# Contributing

Thanks for helping with USBGuard GUI. Bugs and ideas go in the [issues](https://github.com/marcosfariasdevops/usbguard-gui/issues); security problems go through [SECURITY.md](SECURITY.md).

## Before you start

For anything beyond a small fix, open an issue first and say what you plan, so we can agree on the approach before you spend time on it. Read the [ADRs](docs/adr/README.md) behind the part you change: a change that goes against one needs a new ADR. Words the interface shows come from the [glossary](docs/glossary.md), and every string the user reads is a message of the shared code's gettext catalog ([ADR 0026](docs/adr/0026-user-facing-text-in-core.md)); the QML shows those messages and holds no words of its own. The UI follows the [KDE Human Interface Guidelines](https://develop.kde.org/hig/).

## Building and checking

Everything runs in a toolbox made from the CI image, so the host needs only podman and toolbox:

```sh
sh scripts/dev/setup.sh                       # once: the image, its toolbox and the git hooks
sh scripts/dev/box cargo run -p usbguard-gui-kde  # run the app
sh scripts/dev/box cargo fmt --all            # format before committing
sh scripts/dev/box sh scripts/check/rust.sh   # the checks CI runs
```

Licensing follows REUSE: `REUSE.toml` licenses every file as GPL-3.0-or-later (copyright Marcos Farias) except the files copied from USBGuard (GPL-2.0-or-later) and the metainfo files (CC0-1.0), so a new file needs no header; a file under another licence gets its own annotation there and its text in `LICENSES/` (`sh scripts/dev/box sh scripts/check/reuse.sh` checks it).

[`docs/testing.md`](docs/testing.md) says what to test and where; the logic and its tests live in `crates/core`, which has no Qt. Every tool runs with its full rule set and the tree holds zero findings: fix a finding rather than suppress it.

## Translating

A translation is one file, `po/<lang>.po` (`pt_BR.po` is the first), for the one template `po/usbguard-gui.pot`. To add a language, run `msginit --no-translator --locale=<lang> --input=po/usbguard-gui.pot --output=po/<lang>.po` in the box, set `Plural-Forms` in its header to the language's rule, translate every message, and write each term as the glossary for the language says ([`docs/glossary.pt_BR.md`](docs/glossary.pt_BR.md) is the first; add one for a new language and link it from [`docs/glossary.md`](docs/glossary.md)). A message's context says where its words appear. The placeholders (`{device}`) stay as they are, and a message whose English has a mnemonic (an `_` before a letter, in the messages of buttons, menu items and options) keeps one `_` before a letter.

The template follows the code. After a message changes, `sh scripts/dev/box sh scripts/i18n/extract.sh` writes it again, merges it into every `.po` (a changed message becomes fuzzy, a new one untranslated) and drops the entries that left the template. Translate those, remove the `fuzzy` flag, and run `sh scripts/dev/box sh scripts/check/i18n.sh`. CI runs it: it fails on a `.po` that is not in step with the template (a message missing from it or not in the template, an obsolete entry, a `msgfmt --check` error, a wrong `Language` header), and on a translation that loses a placeholder or a mnemonic. Untranslated and fuzzy messages are counted and printed but do not fail it, so changing an English text does not wait for the translations.

`usbguard-gui-common` installs each `po/<lang>.po` as `/usr/share/locale/<lang>/LC_MESSAGES/usbguard-gui.mo`, and the Flatpak bundles it under `/app/share/locale` (`scripts/package/catalog.sh`). To see a translation on screen without a package, build the catalog and run the app with its locale:

```sh
sh scripts/dev/box sh scripts/package/catalog.sh target/locale
sh scripts/dev/box env LANG=pt_BR.UTF-8 USBGUARD_GUI_LOCALEDIR="$PWD/target/locale" cargo run -p usbguard-gui-kde
```

## Commits and pull requests

- Branch from `dev` and open the pull request into `dev`, not `master`.
- Commit headers follow [Conventional Commits](https://www.conventionalcommits.org/): `fix(rules): keep comments when a rule moves`. The hooks `setup.sh` enables check them, and so does CI.
- Keep a pull request to one change, and say in its description which issue it closes (`Closes #12`).
- CI runs on the pull request; it has to pass.

The work happens on a private forge that pushes to this repository, so a pull request is not merged with GitHub's button. Once it is approved, it is merged on that forge with a merge commit that keeps your commits as they are, and GitHub then shows it as merged. Don't rebase it after review starts; to catch up with `dev`, merge `dev` into your branch.

## License

By contributing you agree that your contribution is licensed under the [GPL v3 or later](LICENSE), like the rest of the project.
