# 0035: GitHub is the only forge

Status: accepted, 2026-12-09. Amended by [ADR 0036](0036-dependabot-updates-the-dependencies.md): Dependabot, not Renovate; and by [ADR 0037](0037-ci-caches-written-by-dev.md): ccache for the bridge's C++ in CI. Supersedes [ADR 0023](0023-github-is-the-public-repository.md). Amends [ADR 0001](0001-dev-box.md) (the box's tag), [ADR 0027](0027-ci-runs-side-by-side.md) (CI no longer runs on a local runner) and [ADR 0034](0034-releases-build-on-github.md) (no push mirror).

## Context
The work ran on a private Forgejo on the developer's machine, with its own runners, and a push mirror kept the public GitHub repository in step ([ADR 0023](0023-github-is-the-public-repository.md)). The releases had already moved to GitHub Actions ([ADR 0034](0034-releases-build-on-github.md)). The gate still ran on the local runners, which share a weak host with the forge: pull requests queued, and the package jobs needed images built on that host by hand. Every change to the gate went into two workflow files, contributions on GitHub took a detour through Forgejo, and issues lived where users could not see them. The project is public, and GitHub's hosted runners are faster and free for it.

## Decision
- **GitHub holds everything.** The code, the issues, the milestones, the labels, the pull requests, CI and the releases are on https://github.com/marcosfariasdevops/usbguard-gui; `origin` points at it and `gh` is the tool. Pull requests merge there with a merge commit, never locally. Forgejo's push mirror is gone, and nothing pushes to Forgejo any more.
- **The history kept its numbers.** Forgejo's 206 issues and 182 pull requests (#1 to #388, one sequence on both forges) were imported in order, so the `Refs #n` and `Closes #n` of every commit still name the right item: an issue with its comments, labels, milestone, state and dates; a merged or closed pull request as a closed issue labelled `forgejo-pr`, which names its branches and its merge commit. The one open pull request (#388) was opened again as a real pull request and took its own number.
- **One CI workflow.** `.github/workflows/ci.yml` is the gate: the `check` job (commits, secrets, lint, docs, REUSE, the shared crates with coverage, boundary, packaging, Flatpak, i18n, scripts, cargo deny) and one job per frontend, each in its stage of `.github/ci.Containerfile` built in the job with GitHub's layer cache; per frontend a `package` job that builds the Fedora 45 packages in package-build's image and installs and starts them in package-try's, both built in the job by `scripts/package/ci-image.sh` (ADR 0027's try, without a repository). The schedule runs `cargo deny`'s advisories and the fuzz targets. Branch protection on `dev` and `master` requires the jobs. Every push runs the whole gate: there is no `WIP:` mode, a draft pull request is the way to say it is not ready.
- **The images in `.github/`.** The Containerfiles moved from `.forgejo/` to `.github/`. The box's tag is `localhost/usbguard-gui-ci:<hash of .github/ci.Containerfile>` (`scripts/ci/image.sh`), so a change to the file rebuilds the box with no number to bump. The CI images no longer carry sccache, and the per-pull-request build directories of ADR 0027 (scripts/ci/target.sh) are gone with the runner they were for.
- **The project-setup standard is a reference only.** It ships Forgejo's workflows and `tea`, so this repo no longer syncs from it; `.standard.toml` keeps the name and frontends the scripts read.

## Consequences
- Contributors' pull requests merge on GitHub like any other.
- CI depends on GitHub's runners; the local machine runs only the box.
- The pull requests from before the move are issues on GitHub: their diffs are in the history (the merge commit each names), not in GitHub's pull request view.
- Forgejo's copy is frozen at the move and can be archived.
- Renovate runs as GitHub's app on this repository (replaced by Dependabot, `docs/dependencies.md`).
