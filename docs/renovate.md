# Renovate

[Renovate](https://docs.renovatebot.com/) keeps the pinned versions current. The repository side is `renovate.json`; the bot that runs it is the owner's to provide (below).

## What it updates

Once a week (Monday, before 6:00) it opens pull requests into `dev`, titled `chore(deps): ...` so they pass `scripts/check/commit-header.sh`:

| Pin | Where | Notes |
| --- | --- | --- |
| Cargo crates | `Cargo.toml`, `Cargo.lock` | minor and patch in one pull request; majors alone; the lock file is refreshed weekly |
| Image digests | `FROM` in `.forgejo/*Containerfile`, `scripts/package/image.sh`, `image:` in `.forgejo/workflows` | the Fedora images in one pull request |
| GitHub actions | `.github/workflows` | pinned to a SHA, the `# vN` comment is kept |
| flatpak-builder-lint, flatpak-builder-tools | `.forgejo/ci.Containerfile` | the newest commit of the default branch |
| publicsuffixlist, zizmor, actionlint | `.forgejo/ci.Containerfile` | the version only, see below |
| `RUST_TOOLCHAIN` | `packaging/package.env` | keep it at or below the box's Rust and at or below the Flatpak SDK extension's (`org.freedesktop.Sdk.Extension.rust-stable`) |

## What a pull request still needs by hand

- Pins with a checksum: Renovate cannot compute a hash. A pull request labelled `manual-hash` (publicsuffixlist, zizmor, actionlint, flatpak-builder-tools) changes the version or commit only; push the new `--hash=sha256:...` or `sha256sum` value to its branch (the image build fails until it matches). Renovate leaves a branch it did not write alone.
- Cargo: a change to `Cargo.lock` (label `flatpak-sources`) needs `packaging/flatpak/cargo-sources.json` refreshed: `sh scripts/dev/box sh scripts/package/cargo-sources.sh`, committed to the pull request's branch.
- A change to `.forgejo/ci.Containerfile` needs the image tag in `.forgejo/workflows/ci.yml` bumped (see AGENTS.md).

## What the owner sets up

1. A Forgejo account for the bot, with write access to this repository, and an access token for it (scopes: repository, issue, user read).
2. Run self-hosted Renovate against Forgejo, from a host cron or a scheduled job of any runner, with the token in the environment:

```sh
podman run --rm -e RENOVATE_PLATFORM=gitea -e RENOVATE_ENDPOINT=https://<forge>/api/v1 \
  -e RENOVATE_TOKEN -e RENOVATE_GIT_AUTHOR='Renovate Bot <renovate@<forge>>' \
  -e RENOVATE_GITHUB_COM_TOKEN -e RENOVATE_AUTODISCOVER=false \
  ghcr.io/renovatebot/renovate <owner>/usbguard-gui
```

   `RENOVATE_GITHUB_COM_TOKEN` (a read-only GitHub token) lets Renovate read release notes and commits of the GitHub-hosted dependencies without hitting the anonymous rate limit. Run it daily or weekly; the schedule in `renovate.json` decides when it may open pull requests.
3. Check the config with `npx --yes --package renovate -- renovate-config-validator renovate.json` after editing it.

The public GitHub repository is a mirror (ADR 0023): do not enable Renovate there.
