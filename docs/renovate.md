# Renovate

[Renovate](https://docs.renovatebot.com/) keeps the pinned versions current. The repository side is `renovate.json`; the bot that runs it is the owner's to provide (below).

## What it updates

Once a week (Monday, before 6:00) it opens pull requests into `dev`, titled `chore(deps): ...` so they pass `scripts/check/commit-header.sh`:

| Pin | Where | Notes |
| --- | --- | --- |
| Cargo crates | `Cargo.toml`, `Cargo.lock` | minor and patch in one pull request; majors alone; the lock file is refreshed weekly |
| Image digests | `FROM` in `.github/*Containerfile`, `scripts/package/image.sh`, `image:` in `.github/workflows` | the Fedora images in one pull request |
| GitHub actions | `.github/workflows` | pinned to a SHA, the `# vN` comment is kept |
| flatpak-builder-lint, flatpak-builder-tools | `.github/ci.Containerfile` | the newest commit of the default branch |
| publicsuffixlist, zizmor, actionlint | `.github/ci.Containerfile` | the version only, see below |
| `RUST_TOOLCHAIN` | `packaging/package.env` | keep it at or below the box's Rust and at or below the Flatpak SDK extension's (`org.freedesktop.Sdk.Extension.rust-stable`) |

## What a pull request still needs by hand

- Pins with a checksum: Renovate cannot compute a hash. A pull request labelled `manual-hash` (publicsuffixlist, zizmor, actionlint, flatpak-builder-tools) changes the version or commit only; push the new `--hash=sha256:...` or `sha256sum` value to its branch (the image build fails until it matches). Renovate leaves a branch it did not write alone.
- Cargo: a change to `Cargo.lock` (label `flatpak-sources`) needs `packaging/flatpak/cargo-sources.json` refreshed: `sh scripts/dev/box sh scripts/package/cargo-sources.sh`, committed to the pull request's branch.

## What the owner sets up

1. Install the [Renovate GitHub app](https://github.com/apps/renovate) on this repository only (the owner's account settings, Applications).
2. Check the config with `npx --yes --package renovate -- renovate-config-validator renovate.json` after editing it.

The app reads `renovate.json` from the default branch; its `baseBranchPatterns` sends the pull requests into `dev`, where CI checks them like any other.
