# 0037: CI caches are written by dev; the package builds and the bridge's C++ are cached

Status: accepted, 2026-12-09. Amends [ADR 0035](0035-github-is-the-only-forge.md) (the CI images carry no compiler cache).

## Context
Measured over 11 runs of `ci.yml` on 2026-12-09 (#397): a run took 4 to 6 minutes when its caches were found and 11 to 17 when they were not. GitHub keeps 10 GB of Actions caches per repository and evicts the least recently used past that; the repository held 10.07 GB. Every pull request wrote its own copy of the image layers (`cache-to`, about 1.5 GB of buildkit blobs per pull request ref) and, when its key missed, its cargo builds (0.6 to 0.9 GB per job), which no other ref can read; they evicted dev's, so pushes and later pull requests missed: the kde job went from about 5 to 11 to 17 minutes. In a run that found its cache, `rust.sh kde` still spent about 49 s in each of clippy, test and doc compiling the bridge's C++ (cxx-qt's build script, which a checkout's new mtimes rerun, with an output directory of its own per command), about 150 s of its 160. The package jobs had no cache at all and compiled every crate in release on every run (140 to 380 s), the longest job of most pull requests.

## Decision
- **Only a push to `dev` writes the caches.** The image layers (`cache-to`) and the cargo caches (`actions/cache/save`, after the job, only when its key missed) are written when `SAVE_CACHE` (a push to `dev`) holds; pull requests and `master` only restore. A pull request into `dev` reads `dev`'s caches. The schedule's `fuzz` cache is unchanged.
- **The package jobs keep their build.** Each frontend's package job restores `/ci-cache` (the cargo registry, the release target dir and ccache's directory), mounted into the build container; the key is the image's `rustc -vV` (the image comes from the distro of the moment) and `Cargo.lock`. `stage.sh` reaches the target dir through its fixed path, so the build is the one the release makes; the release itself still builds from nothing (ADR 0034).
- **ccache for the bridge's C++.** The kde stage of `.github/ci.Containerfile` and the package-build image carry ccache; the kde job and the package builds set `CC`/`CXX` to `ccache gcc`/`ccache g++` (the cc crate runs the wrapper) with its directory in the cached `/ci-cache`, so a run recompiles only the C++ whose inputs changed. The build script's output directories keep their paths from run to run, so ccache's entries match. The dev box does not set the variables.

## Consequences
- The caches hold one set per `Cargo.lock` from `dev`, well under the limit, so pull requests find them.
- A pull request that changes `Cargo.lock` or a Containerfile builds from the nearest older cache, and so does every later push of it: nothing it builds is kept until it reaches `dev`.
- A push to `master` finds no cache of its own and builds from nothing (it happens at a release).
- A wrong object from ccache would be a ccache bug; it hashes the compiler, its arguments and every header it reads.

## Alternatives considered
- Pushing the CI images to a registry instead of the layer cache: the image step takes about a minute from the cache, and a registry needs write permissions in the workflow and public packages for forks to pull.
- Restoring the files' mtimes from git so cargo would not rerun the build script: cargo judges sources by mtime, and a commit older than the cached build would keep a stale build.
- Splitting the `check` job: it is not the longest job of a run.
