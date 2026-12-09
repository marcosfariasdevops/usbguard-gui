#!/bin/sh
# Inside a container of the target distro (scripts/package/run.sh, or a job of .github/workflows/release.yml): installs the build
# dependencies, builds and stages a frontend (default kde) with the shared parts, and writes the native packages to <outdir>:
# usbguard-gui-<frontend>, usbguard-gui-helper and usbguard-gui-common (ADR 0024).
# sh scripts/package/build.sh <outdir> [frontend]
set -eu
out=$1 frontend=${2:-}
cd "$(dirname "$0")/../.."
. packaging/package.env
. scripts/package/frontend.sh
format=$(sh scripts/package/family.sh)
build=$(sh scripts/package/deps.sh build "$format" "$FRONTEND")
# why: CI's package-build image (scripts/package/ci-image.sh) holds the dependencies and records the list it was built with; an
# image built from another list is stale, and installing here would hide it
preinstalled=/usr/local/share/usbguard-gui/build-deps
if [ -f "$preinstalled" ]; then
  [ "$(cat "$preinstalled")" = "$build" ] || { echo "the image's build dependencies are not scripts/package/deps.sh's: rebuild it (sh scripts/package/ci-image.sh) and bump its tags in ci.yml" >&2; exit 1; }
  format=preinstalled
fi
# why: $build is a list of packages, one argument each, so it is split on purpose
# shellcheck disable=SC2086
case $format in
  preinstalled) ;;
  deb) apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $build >/dev/null ;;
  # why: rpm-build pulls selinux-policy-targeted, whose %posttrans loads the policy and fails (`Permission denied`, which fails the
  # whole transaction) in an unprivileged runner container. Its closure installs first without scriptlets; the rest installs normally
  rpm)
    dnf install -y -q --setopt=install_weak_deps=False --setopt=tsflags=noscripts rpm-build
    dnf install -y -q --setopt=install_weak_deps=False $build ;;
  # why: a mirror that stalls for 10 s otherwise aborts the whole transaction
  arch) pacman -Syu --noconfirm --needed --disable-download-timeout $build ;;
esac
# why: Debian 13 ships rustc 1.85 and cxx needs 1.88, so deb builds take rustup's toolchain, at the one version package.env pins
# (RUSTUP_HOME caches it)
if [ "$format" = deb ]; then rustup toolchain install "$RUST_TOOLCHAIN" --profile minimal && rustup default "$RUST_TOOLCHAIN"; fi
# why: one date for everything the build stamps in (scripts/package/epoch.sh, which needs git: installed above); cargo, rcc, rpmbuild, dpkg-deb and makepkg read it
SOURCE_DATE_EPOCH=$(sh scripts/package/epoch.sh)
export SOURCE_DATE_EPOCH
stage=$(mktemp -d)
# why: mktemp makes it 0700, and the package would carry that as the mode of its root directory, / on the installed system
chmod 755 "$stage"
sh scripts/package/stage.sh "$stage" "$FRONTEND"
sh scripts/package/native.sh "$stage" "$out"
# why: the packages' build record, named like them by version, distro and architecture (os-release in a shell of its own: its NAME would shadow package.env's)
distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
sh scripts/package/buildinfo.sh > "$out/$PACKAGE-${APP_VERSION:-0.0.0}-$distro-$(uname -m).buildinfo"
