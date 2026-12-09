# 0036: Dependabot updates the dependencies

Status: accepted, 2026-12-09. Amends [ADR 0035](0035-github-is-the-only-forge.md) (Renovate as GitHub's app).

## Context
Renovate ran self-hosted against Forgejo. On GitHub it needs its app installed and an account at its vendor, which never happened, so nothing updated the pins after the move. GitHub has Dependabot built in, with nothing to install, and it covers the pins that change most often: the crates, the images the Containerfiles start from and the actions.

## Decision
- **Dependabot, not Renovate.** `.github/dependabot.yml` updates Cargo, the `FROM` images of `.github/*Containerfile` and the actions in `.github/workflows`, weekly, into `dev`, with `chore(deps)` headers. `renovate.json` is gone.
- **The rest by hand.** The pins Renovate read with its regex managers (images in `scripts/package/image.sh` and the workflows' `image:`, the Containerfile's git commits, pip pins and actionlint, `RUST_TOOLCHAIN`) and its weekly refresh of `Cargo.lock` have no Dependabot equivalent; `docs/dependencies.md` lists them.

## Consequences
- Updates need no third-party app or account.
- The hand-bumped pins drift until someone bumps them; the scheduled `cargo deny` advisories still catch a vulnerable crate.
- A Cargo pull request still needs the Flatpak crate list refreshed on its branch.
