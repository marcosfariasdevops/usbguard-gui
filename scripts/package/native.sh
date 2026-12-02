#!/bin/sh
# Wraps a staging root (scripts/package/stage.sh) in the native package of the distro it runs on, into <outdir>:
# .deb (dpkg-deb), .rpm (rpmbuild) or .pkg.tar.zst (makepkg). Library dependencies come from the binary
# (dpkg-shlibdeps, rpm's own scan, pacman -Qqo); the rest from scripts/package/deps.sh. APP_VERSION is the version,
# mapped to each format's rules for pre-releases (0.2.0-alpha.1: 0.2.0~alpha.1 for deb and rpm, 0.2.0alpha.1 for arch).
# sh scripts/package/native.sh <stagedir> <outdir>
set -eu
stage=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$(dirname "$0")/../.."
. packaging/package.env
version=${APP_VERSION:-0.0.0}
format=$(sh scripts/package/family.sh)
runtime=$(sh scripts/package/deps.sh runtime "$format")
recommends=$(sh scripts/package/deps.sh recommends "$format")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
comma() { printf '%s\n' "$1" | sed '/^$/d' | paste -sd, - | sed 's/,/, /g'; }

case $format in
  deb)
    arch=$(dpkg --print-architecture)
    mkdir -p "$work/root/DEBIAN" "$work/src/debian"
    cp -a "$stage/." "$work/root/"
    # why: cp -a copies the staging directory's mode onto the package root (./, the installed /); dpkg-deb packs it as it finds it
    chmod 755 "$work/root"
    # why: dpkg-shlibdeps reads debian/control from the directory it runs in, so it gets a minimal one
    printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$NAME" "$NAME" > "$work/src/debian/control"
    libs=$(cd "$work/src" && dpkg-shlibdeps -O "$work/root/usr/bin/$NAME" | sed -n 's/^shlibs:Depends=//p')
    cat > "$work/root/DEBIAN/control" <<EOF
Package: $NAME
Version: $(printf '%s' "$version" | sed 's/-/~/')
Architecture: $arch
Maintainer: $MAINTAINER
Installed-Size: $(du -sk "$stage" | cut -f1)
Depends: $libs, $(comma "$runtime")
Recommends: $(comma "$recommends")
Section: admin
Priority: optional
Description: $SUMMARY
EOF
    # why: Debian and Ubuntu builds share dist/ and a release's assets, so the file name carries the distro. os-release is read in a shell of
    # its own: its NAME would otherwise shadow package.env's NAME in the subshell
    distro=$(env -i sh -c ". /etc/os-release && echo \"\$ID\$VERSION_ID\"")
    dpkg-deb --root-owner-group --build "$work/root" "$out/${NAME}_$(printf '%s' "$version" | sed 's/-/~/')_${distro}_$arch.deb"
    ;;
  rpm)
    mkdir -p "$work/top"
    {
      echo "%global debug_package %{nil}"
      echo "Name: $NAME"
      echo "Version: $(printf '%s' "$version" | sed 's/-/~/')"
      echo "Release: 1%{?dist}"
      echo "Summary: $SUMMARY"
      echo "License: $LICENSE"
      printf '%s\n' "$runtime" | while read -r p; do echo "Requires: $p"; done
      for p in $recommends; do echo "Recommends: $p"; done
      printf '\n%%description\n%s\n\n%%install\ncp -a %s/. %%{buildroot}/\n\n%%files\n' "$SUMMARY" "$stage"
      (cd "$stage" && find . -type f -o -type l | sed 's|^\.||' | sort)
    } > "$work/$NAME.spec"
    rpmbuild -bb --define "_topdir $work/top" --define "_rpmdir $work/rpms" "$work/$NAME.spec"
    find "$work/rpms" -name '*.rpm' -exec cp {} "$out/" \;
    ;;
  arch)
    libs=$(readelf -d "$stage/usr/bin/$NAME" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | while read -r lib; do
      path=$(ldd "$stage/usr/bin/$NAME" | awk -v l="$lib" '$1 == l { print $3 }')
      # why: the loader's ldd line has no "=> path"; glibc, which owns it, comes in through libc.so.6
      [ -z "$path" ] || pacman -Qqo "$path"
    done | sort -u)
    # why: makepkg refuses to run as root, and a CI job or container runs as root
    id builder >/dev/null 2>&1 || useradd -m builder
    chmod -R a+rX "$stage"
    cat > "$work/PKGBUILD" <<EOF
pkgname=$NAME
pkgver=$(printf '%s' "$version" | sed 's/-//')
pkgrel=1
pkgdesc="$SUMMARY"
arch=($(uname -m))
license=('$LICENSE')
depends=($({ printf '%s\n' "$libs"; printf '%s\n' "$runtime"; } | sed "/^$/d; s/.*/'&'/" | tr '\n' ' '))
optdepends=($(printf '%s' "$recommends" | tr '\n' ' '))
options=(!debug)
package() { cp -a "$stage/." "\$pkgdir/"; }
EOF
    # why: PKGDEST must not be $work/pkg, which makepkg uses (and wipes) as its own pkgdir base
    mkdir -p "$work/out"
    chown -R builder "$work"
    (cd "$work" && su builder -c "PKGDEST='$work/out' makepkg --nodeps --force")
    cp "$work"/out/*.pkg.tar.* "$out/"
    ;;
esac
ls "$out"
