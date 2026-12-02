#!/bin/sh
# Tests of the release and packaging scripts that need no build: the version check, the choice of the newest package file, tag.sh
# in a throwaway repository (promotion, the origin/master check), metainfo.sh failing on a git error, the pinned images and the
# i18n extraction failing on a malformed call. Run it in the dev box: sh scripts/dev/box sh scripts/check/scripts.sh
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp" "$root/crates/zz-extract-test"' EXIT
# why: the throwaway repositories must not read the user's git configuration (hooks, signing, default branch)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.com GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.com
fails=0
fail() { echo "FAIL: $1" >&2; fails=$((fails + 1)); }
# expect <description> <expected status> <expected text in the output, or empty> <command...>
expect() {
  desc=$1 want=$2 text=$3
  shift 3
  code=0
  out=$("$@" 2>&1) || code=$?
  if [ "$want" = ok ] && [ "$code" != 0 ]; then fail "$desc: exit $code, wanted 0: $out"; return; fi
  if [ "$want" = fail ] && [ "$code" = 0 ]; then fail "$desc: exit 0, wanted a failure: $out"; return; fi
  case $out in *"$text"*) ;; *) fail "$desc: wanted \"$text\" in: $out" ;; esac
}

# version.sh: only release versions pass
cd "$root"
tag_version() { CI_COMMIT_TAG=$1 sh scripts/release/version.sh; }
expect 'version: stable' ok 0.2.0 tag_version v0.2.0
expect 'version: beta' ok 0.2.0-beta.3 tag_version v0.2.0-beta.3
expect 'version: alpha' ok 0.2.0-alpha.1 tag_version v0.2.0-alpha.1
# why: the single quotes keep the shell from expanding the command substitution: the check feeds it to tag_version as text
# shellcheck disable=SC2016
expect 'version: command substitution' fail 'not a release version' tag_version 'v1$(id)'
expect 'version: semicolon' fail 'not a release version' tag_version 'v1.0.0;id'
expect 'version: quote' fail 'not a release version' tag_version "v1.0.0'"
expect 'version: two numbers' fail 'not a release version' tag_version v0.2
expect 'version: rc' fail 'not a release version' tag_version v0.2.0-rc.1
expect 'version: trailing newline text' fail 'not a release version' tag_version "v0.2.0
x"

# newest.sh: version order, not name order
mkdir "$tmp/dist"
for v in 0.9.0 0.10.0 0.2.0~alpha.1; do : > "$tmp/dist/usbguard-gui_${v}_debian13_amd64.deb"; done
expect 'newest: 0.10.0 after 0.9.0' ok 'usbguard-gui_0.10.0_debian13_amd64.deb' sh scripts/package/newest.sh "$tmp"/dist/usbguard-gui_*_debian13_amd64.deb
expect 'newest: no file' fail 'no package file' sh scripts/package/newest.sh "$tmp"/dist/nothing-*.deb

# tag.sh, in a throwaway repository with its own origin
repo=$tmp/repo
mkdir -p "$repo/scripts/release"
cp "$root/scripts/release/tag.sh" "$repo/scripts/release/"
git init -q -b master "$repo"
cd "$repo"
commit() { git commit -q --allow-empty -m "$1"; }
release() { sh scripts/release/tag.sh "$@"; }
commit 'chore: start'
git tag v0.1.0
commit 'feat: a feature'
git tag v0.2.0-alpha.1
expect 'tag: alpha to beta with no new commit' ok 'next release v0.2.0-beta.1 ' release --channel beta --dry-run
expect 'tag: alpha to stable with no new commit' ok 'next release v0.2.0 ' release --channel stable --dry-run
expect 'tag: same channel, nothing new' ok 'nothing to release' release --channel alpha --dry-run
expect 'tag: dry run says it fetched nothing' ok 'nothing fetched' release --channel beta --dry-run
git tag v0.2.0-beta.1
expect 'tag: beta to stable with no new commit' ok 'next release v0.2.0 ' release --channel stable --dry-run
expect 'tag: beta, nothing new' ok 'nothing to release' release --channel beta --dry-run
expect 'tag: lower channel, nothing new' ok 'nothing to release' release --channel alpha --dry-run
commit 'fix: a fix'
expect 'tag: a new commit counts up the channel' ok 'next release v0.2.0-beta.2 ' release --channel beta --dry-run
expect 'tag: a new commit, alpha after beta' fail 'sorts below' release --channel alpha --dry-run
git tag -d v0.2.0-beta.1 >/dev/null
git tag v0.2.0
expect 'tag: stable newest, nothing new' ok 'nothing to release' release --channel stable --dry-run
expect 'tag: stable newest, nothing new (beta)' ok 'nothing to release' release --channel beta --dry-run

# tag.sh tagging: HEAD must be origin/master
git init -q --bare -b master "$tmp/origin.git"
git remote add origin "$tmp/origin.git"
git push -q origin master --tags
commit 'feat: another feature'
expect 'tag: HEAD ahead of origin/master' fail 'HEAD is not origin/master' release --channel alpha
git push -q origin master
expect 'tag: HEAD is origin/master' ok 'tagged v0.3.0-alpha.1' release --channel alpha
git push -q origin v0.3.0-alpha.1
# a tag that exists only on the remote counts for the next version
git clone -q "$tmp/origin.git" "$tmp/other"
(cd "$tmp/other" && git tag v0.3.0-alpha.2 && git push -q origin v0.3.0-alpha.2)
commit 'fix: one more'
git push -q origin master
expect 'tag: remote-only tags are fetched first' ok 'tagged v0.3.0-alpha.3' release --channel alpha
# a diverged local master
git reset -q --hard HEAD~1
commit 'fix: a different one'
expect 'tag: diverged master' fail 'HEAD is not origin/master' release --channel alpha
git checkout -q -b topic
expect 'tag: not on master' fail 'release from master' release --channel alpha

# metainfo.sh: a git failure fails it, instead of a metainfo with releases missing
cd "$root"
nogit=$tmp/nogit
mkdir -p "$nogit/scripts/package" "$nogit/scripts/release" "$nogit/packaging"
cp scripts/package/metainfo.sh "$nogit/scripts/package/"
cp scripts/release/version.sh "$nogit/scripts/release/"
cp packaging/package.env packaging/*.metainfo.xml "$nogit/packaging/"
expect 'metainfo: outside a repository' fail '' sh "$nogit/scripts/package/metainfo.sh"
expect 'metainfo: in this repository' ok '<releases>' sh scripts/package/metainfo.sh

# the images the workflows name are the ones image.sh names (and each is pinned by a digest)
for target in fedora-45 debian-13 ubuntu-26.04 arch; do
  image=$(sh scripts/package/image.sh "$target" x86_64)
  case $image in *@sha256:*) ;; *) fail "image.sh: $image is not pinned by a digest" ;; esac
  grep -q "image: '$image'" .forgejo/workflows/release.yml || fail "release.yml does not use $image for $target"
done
# why: the foreign architectures' images (arch-aarch64, arch-riscv64) are not in release.yml's matrix, but are pinned all the same
for arch in aarch64 riscv64; do
  image=$(sh scripts/package/image.sh arch "$arch")
  case $image in *@sha256:*) ;; *) fail "image.sh: $image (arch, $arch) is not pinned by a digest" ;; esac
done
# why: package-build runs in localhost/usbguard-gui-package-build (ci-image.sh), whose base is the Fedora 45 digest image.sh names
fedora=$(sh scripts/package/image.sh fedora-45 x86_64)
grep -q "^FROM $fedora\$" .forgejo/package-build.Containerfile || fail "package-build.Containerfile does not start FROM $fedora"
unpinned=$(grep -h 'image: ' .forgejo/workflows/*.yml | grep -v 'localhost/' | grep -v 'matrix.image' | grep -v '@sha256:' || true)
[ -z "$unpinned" ] || fail "a workflow image is not pinned by a digest: $unpinned"

# extract.sh: a malformed call is reported and fails; nothing is hidden
mkdir -p "$tmp/qml"
bad=$tmp/qml/bad.qml
# why: an unterminated regular expression is what xgettext warns about (a call with a missing argument it does not)
printf 'import QtQuick\nItem { property string a: i18n("x"); property var b: /unterminated }\n' > "$bad"
if command -v xgettext >/dev/null; then
  # why: the script reads crates/**.qml; the same xgettext call on a stray file shows the warning the script must not drop
  warned=$(xgettext --language=JavaScript --from-code=UTF-8 -ki18n:1 -ki18nc:1c,2 --output=- "$bad" 2>&1 >/dev/null || true)
  [ -n "$warned" ] || fail "xgettext did not warn about the malformed call: the extract test proves nothing"
  mkdir -p "$root/crates/zz-extract-test"
  cp "$bad" "$root/crates/zz-extract-test/bad.qml"
  expect 'extract: malformed call' fail 'xgettext warned' sh scripts/i18n/extract.sh "$tmp/out.pot"
  rm -rf "$root/crates/zz-extract-test"
fi

[ "$fails" = 0 ] || { echo "$fails script checks failed" >&2; exit 1; }
echo "script checks passed"
