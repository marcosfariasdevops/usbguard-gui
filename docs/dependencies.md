# Dependencies

GitHub's [Dependabot](https://docs.github.com/en/code-security/dependabot/dependabot-version-updates) keeps most pinned versions current ([ADR 0036](adr/0036-dependabot-updates-the-dependencies.md)). Its configuration is `.github/dependabot.yml`; it needs nothing installed.

## What Dependabot updates

Once a week (Monday, 6:00 Lisbon time) it opens pull requests into `dev`, titled `chore(deps): ...` so they pass `scripts/check/commit-header.sh`, and CI checks them like any other:

| Pin | Where | Notes |
| --- | --- | --- |
| Cargo crates | `Cargo.toml`, `Cargo.lock` | minor and patch in one pull request, majors alone |
| Image digests | `FROM` in `.github/*Containerfile` | the Fedora images in one pull request |
| GitHub actions | `.github/workflows` | pinned to a SHA, the `# vN` comment is kept; all in one pull request |

A Cargo pull request (label `flatpak-sources`) still needs `packaging/flatpak/cargo-sources.json` refreshed: `sh scripts/dev/box sh scripts/package/cargo-sources.sh`, committed to the pull request's branch (the `check` job fails until it is).

## What is bumped by hand

Dependabot reads only its ecosystems' own files, so these pins are checked now and then and bumped in a pull request of their own:

| Pin | Where | Notes |
| --- | --- | --- |
| Image digests | `scripts/package/image.sh`, `image:` in `.github/workflows` | `name:tag@sha256:...` |
| flatpak-builder-lint, flatpak-builder-tools | `.github/ci.Containerfile` | the newest commit of the default branch; flatpak-builder-tools' `sha256sum` with it |
| publicsuffixlist, zizmor, actionlint | `.github/ci.Containerfile` | the version and its `--hash=sha256:...` or `sha256sum` value together |
| `RUST_TOOLCHAIN` | `packaging/package.env` | keep it at or below the box's Rust and at or below the Flatpak SDK extension's (`org.freedesktop.Sdk.Extension.rust-stable`) |
| `Cargo.lock` as a whole | `Cargo.lock` | `sh scripts/dev/box cargo update` refreshes the transitive crates Dependabot leaves alone |
