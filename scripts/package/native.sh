#!/bin/sh
# Wraps each package root of a staging directory (scripts/package/stage.sh: one directory per package, named by it) in the
# native package of the distro it runs on, into <outdir>: .deb (dpkg-deb), .rpm (rpmbuild) or .pkg.tar.zst (makepkg).
# Library dependencies come from the binaries (dpkg-shlibdeps, rpm's own scan, pacman -Qqo); the rest from
# scripts/package/deps.sh. A frontend's package depends on usbguard-gui-common at its own version and on usbguard-gui-helper at
# that version or newer; usbguard-gui-common holds no code and is independent of the architecture (ADR 0024). APP_VERSION is the
# version, mapped to each format's rules for pre-releases (0.2.0-alpha.1: 0.2.0~alpha.1 for deb and rpm, 0.2.0alpha.1 for arch).
# sh scripts/package/native.sh <stagedir> <outdir>
set -eu
stage=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
version=${APP_VERSION:-0.0.0}
format=$(sh scripts/package/family.sh)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
comma() { printf '%s\n' "$1" | sed '/^$/d' | paste -sd, - | sed 's/,/, /g'; }
case $format in
  deb | rpm) pkgver=$(printf '%s' "$version" | sed 's/-/~/') ;;
  arch) pkgver=$(printf '%s' "$version" | sed 's/-//') ;;
esac

# package <name> <root>: one package of the staging directory
package() {
  name=$1 root=$2 part=${1#"$NAME"-}
  case $part in
    helper) summary=$HELPER_SUMMARY ;;
    common) summary=$COMMON_SUMMARY ;;
    *) frontend=$part; . scripts/package/frontend.sh; summary=$SUMMARY ;;
  esac
  runtime=$(sh scripts/package/deps.sh runtime "$format" "$part")
  # why: 0.1.0-alpha.1 shipped one package, plain $NAME, which owned the Helper's files that $NAME-helper owns now. There is no upgrade
  # path from it (ADR 0024), so the Helper's package conflicts with it: the package manager offers to remove it instead of clashing on files
  conflicts=
  [ "$part" != helper ] || conflicts=$NAME
  recommends=$(sh scripts/package/deps.sh recommends "$format" "$part")
  # why: the frontends share one Helper and one catalog, installed once (ADR 0024): the catalog at the very version the frontend's text
  # was written for, the Helper at least as new as the calls it answers
  case $part in
    helper | common) ;;
    *)
      case $format in
        deb) own="$NAME-common (= $pkgver)
$NAME-helper (>= $pkgver)" ;;
        rpm) own="$NAME-common = $pkgver
$NAME-helper >= $pkgver" ;;
        arch) own="$NAME-common=$pkgver
$NAME-helper>=$pkgver" ;;
      esac
      runtime=$(printf '%s\n%s\n' "$own" "$runtime") ;;
  esac
  # the ELF programs, whose libraries are dependencies too
  elves=$(cd "$root" && find usr/bin usr/libexec -type f -perm -u+x 2>/dev/null | sort)
  any=false
  [ "$part" = common ] && any=true
  case $format in
    deb) deb "$root" ;;
    rpm) rpm_ "$root" ;;
    arch) arch_ "$root" ;;
  esac
}

deb() {
  arch=$(dpkg --print-architecture)
  [ "$any" = false ] || arch=all
  rm -rf "$work/root" "$work/src"
  mkdir -p "$work/root/DEBIAN" "$work/src/debian"
  cp -a "$1/." "$work/root/"
  # why: cp -a copies the staging directory's mode onto the package root (./, the installed /); dpkg-deb packs it as it finds it
  chmod 755 "$work/root"
  libs=
  if [ -n "$elves" ]; then
    # why: dpkg-shlibdeps reads debian/control from the directory it runs in, so it gets a minimal one
    printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$name" "$name" > "$work/src/debian/control"
    # why: one path per line, split on purpose
    # shellcheck disable=SC2046
    libs=$(cd "$work/src" && dpkg-shlibdeps -O $(printf '%s\n' "$elves" | sed "s|^|$work/root/|") | sed -n 's/^shlibs:Depends=//p' | tr ',' '\n' | sed 's/^ *//')
  fi
  {
    echo "Package: $name"
    echo "Version: $pkgver"
    echo "Architecture: $arch"
    echo "Maintainer: $MAINTAINER"
    echo "Installed-Size: $(du -sk "$1" | cut -f1)"
    depends=$(comma "$(printf '%s\n%s\n' "$libs" "$runtime")")
    [ -z "$depends" ] || echo "Depends: $depends"
    [ -z "$recommends" ] || echo "Recommends: $(comma "$recommends")"
    [ -z "$conflicts" ] || printf 'Conflicts: %s\nReplaces: %s\n' "$conflicts" "$conflicts"
    echo "Section: admin"
    echo "Priority: optional"
    echo "Description: $summary"
  } > "$work/root/DEBIAN/control"
  # why: Debian and Ubuntu builds share dist/ and a release's assets, so the file name carries the distro. os-release is read in a shell of
  # its own: its NAME would otherwise shadow package.env's NAME in the subshell
  distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
  dpkg-deb --root-owner-group --build "$work/root" "$out/${name}_${pkgver}_${distro}_$arch.deb"
}

rpm_() {
  rm -rf "$work/top" "$work/rpms"
  mkdir -p "$work/top"
  {
    echo "%global debug_package %{nil}"
    echo "Name: $name"
    echo "Version: $pkgver"
    echo "Release: 1%{?dist}"
    echo "Summary: $summary"
    echo "License: $LICENSE"
    [ "$any" = false ] || echo "BuildArch: noarch"
    printf '%s\n' "$runtime" | sed '/^$/d' | while read -r p; do echo "Requires: $p"; done
    for p in $recommends; do echo "Recommends: $p"; done
    [ -z "$conflicts" ] || echo "Conflicts: $conflicts"
    printf '\n%%description\n%s\n\n%%install\ncp -a %s/. %%{buildroot}/\n\n%%files\n' "$summary" "$1"
    (cd "$1" && find . -type f -o -type l | sed 's|^\.||' | sort)
  } > "$work/$name.spec"
  rpmbuild -bb --define "_topdir $work/top" --define "_rpmdir $work/rpms" "$work/$name.spec"
  find "$work/rpms" -name '*.rpm' -exec cp {} "$out/" \;
}

arch_() {
  libs=$(printf '%s\n' "$elves" | sed '/^$/d' | while read -r elf; do
    readelf -d "$1/$elf" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | while read -r lib; do
      path=$(ldd "$1/$elf" | awk -v l="$lib" '$1 == l { print $3 }')
      # why: the loader's ldd line has no "=> path"; glibc, which owns it, comes in through libc.so.6
      [ -z "$path" ] || pacman -Qqo "$path"
    done
  done | sort -u)
  arch=$(uname -m)
  [ "$any" = false ] || arch=any
  # why: makepkg refuses to run as root, and a CI job or container runs as root
  id builder >/dev/null 2>&1 || useradd -m builder
  chmod -R a+rX "$1"
  rm -rf "$work/pkgbuild"
  mkdir -p "$work/pkgbuild/out"
  cat > "$work/pkgbuild/PKGBUILD" <<EOF
pkgname=$name
pkgver=$pkgver
pkgrel=1
pkgdesc="$summary"
arch=($arch)
license=('$LICENSE')
depends=($({ printf '%s\n' "$libs"; printf '%s\n' "$runtime"; } | sed "/^$/d; s/.*/'&'/" | tr '\n' ' '))
optdepends=($(printf '%s' "$recommends" | tr '\n' ' '))
conflicts=($conflicts)
options=(!debug)
package() { cp -a "$1/." "\$pkgdir/"; }
EOF
  # why: PKGDEST must not be the pkg directory beside the PKGBUILD, which makepkg uses (and wipes) as its own pkgdir base. mktemp made
  # the work directory 0700, and makepkg runs as builder
  chmod 755 "$work"
  chown -R builder "$work/pkgbuild"
  (cd "$work/pkgbuild" && su builder -c "PKGDEST='$work/pkgbuild/out' makepkg --nodeps --force")
  cp "$work"/pkgbuild/out/*.pkg.tar.* "$out/"
}

found=0
for root in "$stage"/*/; do
  [ -d "$root" ] || continue
  package "$(basename "$root")" "${root%/}"
  found=$((found + 1))
done
[ "$found" -gt 0 ] || { echo "no package root in $stage (scripts/package/stage.sh)" >&2; exit 1; }
ls "$out"
