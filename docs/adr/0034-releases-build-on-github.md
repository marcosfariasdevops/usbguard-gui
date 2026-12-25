# 0034: Releases build on GitHub Actions

Status: accepted, 2026-12-09. Amends [ADR 0003](0003-packaging-and-releases.md) (where and how a release is built and published) and [ADR 0023](0023-github-is-the-public-repository.md) (releases on both forges); [ADR 0031](0031-reproducible-package-builds.md)'s check moves with the release. Amended by [ADR 0035](0035-github-is-the-only-forge.md): the tag is pushed to GitHub directly, there is no mirror. Amended by [ADR 0039](0039-releases-tagged-on-github.md): the tag is made on GitHub after an approval. Amended by [ADR 0040](0040-shorter-release.md): `try` is a step of the build job.

## Context
The release workflow ran on the Forgejo runner, on the developer's own machine: eight package builds, as many rebuilds for the reproducibility check and tries, two Flatpak bundles, the gate run again on the tagged commit. A release took hours of the machine and left gigabytes of images, caches and packages behind. The packages were published on the private Forgejo first and copied to GitHub, which is where users download them ([ADR 0023](0023-github-is-the-public-repository.md)). The aarch64 and riscv64 packages took a manual dispatch and hours under qemu on the same machine.

## Decision
- **The release runs on GitHub.** `.github/workflows/release.yml` runs on a `v*` tag the push mirror carries to GitHub, and by hand (`workflow_dispatch`, the tag as input) for a tag that was pushed before the workflow could run. Forgejo has no release workflow; `scripts/release/tag.sh` stays the way to tag.
- **The gate is ci.yml's run on the tagged commit.** The tag must name a commit on `master`, and the release waits until `.github/workflows/ci.yml` has finished on that commit's push and stops unless it passed: the whole gate (including `cargo deny`) already ran there, so the release does not run it again.
- **The same jobs, in parallel.** Per target and frontend a `build` (the distro's image, run with `docker run` as `scripts/package/run.sh` does), a `reproduce` that builds again from a clone at another path and compares (ADR 0031), and a `try` in the bare image; beside them the SBOMs and one Flatpak bundle per frontend. The jobs hand their files on as workflow artifacts, kept seven days, not in a cache volume.
- **Published on GitHub only.** One `publish` job, after every other passed, writes `SHA256SUMS` over all the files (signed with minisign when the GitHub Actions secret `RELEASE_SIGNING_KEY` holds the key) and uploads everything with `scripts/release/github.sh`, with the workflow's own token (Contents write). The Forgejo release of a tag holds no packages.
- **No foreign-architecture workflow.** `release-foreign.yml` and its scripts are gone. aarch64 and riscv64 packages are built by hand with `scripts/package/run.sh <target> aarch64` when needed; GitHub's native arm64 runners are the way to bring aarch64 back into the release.

## Consequences
- A release costs the developer's machine nothing, and its jobs run side by side.
- The release depends on GitHub's runners and on the push mirror: a tag that has not reached GitHub does not release.
- The release's build has no cache: every target compiles from scratch, which is also what the reproducibility check wants.
