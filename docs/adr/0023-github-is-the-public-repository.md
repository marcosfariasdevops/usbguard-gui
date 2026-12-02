# 0023: GitHub is the public repository: releases and CI there too

Status: accepted, 2026-12-02. Amends [ADR 0003](0003-packaging-and-releases.md) (where a release's packages are published).

## Context
The Forgejo instance where the work happens is private. Users find the app, download the packages and file issues on the public GitHub repository, which `packaging/package.env` (`VCS_URL`) and the README already point at. A Forgejo push mirror keeps GitHub's branches and tags in step, but the release workflows attached the packages to the Forgejo release only, and a pull request a contributor opens on GitHub ran no check.

## Decision
- **Forgejo stays the work forge, GitHub the public one.** Issues, branches, pull requests, CI and releases run on Forgejo as before. A push mirror (repository settings, a fine-grained GitHub token with Contents and Workflows write on this repository) pushes every branch and tag to GitHub on each push. It overwrites GitHub's refs, so nothing is merged or pushed on GitHub itself.
- **Releases on both.** After the Forgejo upload, each upload step of `.forgejo/workflows/release.yml` and `release-foreign.yml` runs `scripts/release/github.sh` with the same files: it makes the GitHub release of the tag (the tag's notes, pre-release for `-alpha.N` and `-beta.N`) and replaces any asset of the same name. The token is the Forgejo Actions secret `GH_RELEASE_TOKEN` (Contents write on the repository), read from the environment. GitHub makes a missing tag on the default branch when it makes a release, so the script first waits until the mirror shows the tag at the tagged commit, and fails after ten minutes.
- **CI on both.** `.github/workflows/ci.yml` runs the check job's steps of `.forgejo/workflows/ci.yml` (commits, gitleaks, docs, rust, packaging, Flatpak, i18n, scripts, deps) on GitHub's runners, in the image `.forgejo/ci.Containerfile` describes, built in the job with GitHub's layer cache. It runs on pull requests and on pushes to `dev` and `master`, which the mirror makes. The package build and try stay on Forgejo: their images live on its runner's host.
- **A contribution on GitHub** is fetched from `refs/pull/<n>/head`, pushed to a Forgejo branch and merged there through a pull request with a merge commit; the commits keep their hashes, so once the mirror pushes the branch GitHub marks the contributor's pull request merged.

## Consequences
- A change to the gate's steps goes in both workflow files.
- The token expires: renew it in the push mirror and in the `GH_RELEASE_TOKEN` secret. Without the Workflows permission the mirror cannot push `.github/workflows/`, and the whole push fails.
- GitHub's `releases/latest` names the newest release that is not a pre-release, so it is empty until the first stable release.
- Issues opened on GitHub are not copied; one that becomes work gets a Forgejo issue that links it.
