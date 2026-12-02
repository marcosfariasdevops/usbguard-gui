#!/bin/sh
# Inside a container of the target distro (scripts/package/run.sh, or a release.yml job): installs the build
# dependencies, builds and stages the app, and writes the native package to <outdir>.
# sh scripts/package/build.sh <outdir>
set -eu
out=$1
cd "$(dirname "$0")/../.."
. packaging/package.env
format=$(sh scripts/package/family.sh)
build=$(sh scripts/package/deps.sh build "$format")
case $format in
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
stage=$(mktemp -d)
# why: mktemp makes it 0700, and the package would carry that as the mode of its root directory, / on the installed system
chmod 755 "$stage"
sh scripts/package/stage.sh "$stage"
sh scripts/package/native.sh "$stage" "$out"
