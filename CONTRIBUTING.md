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

[`docs/testing.md`](docs/testing.md) says what to test and where; the logic and its tests live in `crates/core`, which has no Qt. Every tool runs with its full rule set and the tree holds zero findings: fix a finding rather than suppress it.

## Commits and pull requests

- Branch from `dev` and open the pull request into `dev`, not `master`.
- Commit headers follow [Conventional Commits](https://www.conventionalcommits.org/): `fix(rules): keep comments when a rule moves`. The hooks `setup.sh` enables check them, and so does CI.
- Keep a pull request to one change, and say in its description which issue it closes (`Closes #12`).
- CI runs on the pull request; it has to pass.

The work happens on a private forge that pushes to this repository, so a pull request is not merged with GitHub's button. Once it is approved, it is merged on that forge with a merge commit that keeps your commits as they are, and GitHub then shows it as merged. Don't rebase it after review starts; to catch up with `dev`, merge `dev` into your branch.

## License

By contributing you agree that your contribution is licensed under the [GPL v3 or later](LICENSE), like the rest of the project.
