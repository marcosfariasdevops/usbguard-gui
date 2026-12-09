#!/bin/sh
# Tests of the release and packaging scripts that need no build: the version check, the choice of the newest package file, tag.sh
# in a throwaway repository (promotion, the origin/master check), metainfo.sh failing on a git error, the pinned images,
# the i18n extraction and check (no QML read; words in the QML and a frontend's own message not on the allowlist fail), the
# pseudo-translation, and the packaged desktop file with its actions named in the catalog's languages. Run it in the dev box:
# sh scripts/dev/box sh scripts/check/scripts.sh
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp" "$root/crates/zz-extract-test" "$root/crates/frontend-zz"' EXIT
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

# compare.sh: the same shared packages pass, whatever the frontend's; one changed byte in a shared one fails; the build record is left out
mkdir "$tmp/a" "$tmp/b"
for d in a b; do printf pkg > "$tmp/$d/usbguard-gui-helper_1_all.deb"; printf "kde-%s" "$d" > "$tmp/$d/usbguard-gui-kde_1_all.deb"; done
printf one > "$tmp/a/x.buildinfo"
printf two > "$tmp/b/x.buildinfo"
expect 'compare: same shared packages' ok reproducible sh scripts/package/compare.sh "$tmp/a" "$tmp/b"
expect 'compare: a frontend that differs is reported' ok 'known difference' sh scripts/package/compare.sh "$tmp/a" "$tmp/b"
printf other > "$tmp/b/usbguard-gui-helper_1_all.deb"
expect 'compare: changed shared package' fail 'the two builds differ' sh scripts/package/compare.sh "$tmp/a" "$tmp/b"
rm "$tmp"/a/usbguard-gui-helper_1_all.deb
expect 'compare: no shared package' fail 'no shared package' sh scripts/package/compare.sh "$tmp/a" "$tmp/b"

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
cp scripts/package/metainfo.sh scripts/package/frontend.sh "$nogit/scripts/package/"
cp scripts/frontends.sh .standard.toml "$nogit/"
cp scripts/release/version.sh "$nogit/scripts/release/"
cp packaging/package.env packaging/*.metainfo.xml "$nogit/packaging/"
expect 'metainfo: outside a repository' fail '' sh "$nogit/scripts/package/metainfo.sh"
expect 'metainfo: in this repository' ok '<releases>' sh scripts/package/metainfo.sh

# rust-version is the toolchain the Debian and Ubuntu packages build with: that build is the MSRV test
toolchain=$(sed -n 's/^RUST_TOOLCHAIN=//p' packaging/package.env)
grep -q "^rust-version = \"$toolchain\"" Cargo.toml || fail "Cargo.toml's rust-version is not RUST_TOOLCHAIN ($toolchain)"
for c in crates/*/Cargo.toml; do
  grep -q '^rust-version.workspace = true' "$c" || fail "$c does not inherit rust-version"
done

# checksums.sh: sorted sums over every file, signed only when a key is set (a stub minisign stands in for the real one)
sums=$tmp/sums
mkdir -p "$sums/bin"
printf a > "$sums/b.deb"
printf b > "$sums/a.flatpak"
printf c > "$sums/c.cdx.json"
# why: a SHA256SUMS of an earlier run must not be summed again
printf old > "$sums/SHA256SUMS"
mkdir "$sums/dir"
# why: as above, the stub's variables expand when it runs
# shellcheck disable=SC2016
printf '#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in -x) shift; out=$1 ;; esac; shift; done\necho signed > "$out"\n' > "$tmp/minisign"
chmod +x "$tmp/minisign"
sum_dir=$tmp/sumfiles
mkdir -p "$sum_dir"
cp "$sums/b.deb" "$sums/a.flatpak" "$sums/c.cdx.json" "$sums/SHA256SUMS" "$sum_dir/"
expect 'checksums: unsigned without a key' ok 'published unsigned' sh scripts/release/checksums.sh "$sum_dir"
[ ! -e "$sum_dir/SHA256SUMS.sig" ] || fail 'checksums: a signature without a key'
[ "$(awk '{ print $2 }' "$sum_dir/SHA256SUMS" | tr '\n' ' ')" = 'a.flatpak b.deb c.cdx.json ' ] || fail "checksums: wrong list: $(cat "$sum_dir/SHA256SUMS")"
(cd "$sum_dir" && sha256sum -c --quiet SHA256SUMS) || fail 'checksums: sha256sum -c rejects the file'
mkdir "$tmp/fakebin"
cp "$tmp/minisign" "$tmp/fakebin/minisign"
signed() { PATH="$tmp/fakebin:$PATH" MINISIGN_KEY=secret sh scripts/release/checksums.sh "$sum_dir"; }
expect 'checksums: signed with a key' ok 'SHA256SUMS.sig' signed
[ -s "$sum_dir/SHA256SUMS.sig" ] || fail 'checksums: no signature with a key'
expect 'checksums: the sums do not list themselves' ok '' sh -c "! grep -q SHA256SUMS '$sum_dir/SHA256SUMS'"
# the public key is published beside the signature, only when there is one and the sums are signed
printf 'RWQkey\n' > "$tmp/minisign.pub"
expect 'checksums: the public key follows the signature' ok 'minisign.pub' sh -c "PATH='$tmp/fakebin':\$PATH MINISIGN_KEY=secret sh scripts/release/checksums.sh '$sum_dir' '$tmp/minisign.pub'"
grep -q minisign.pub "$sum_dir/SHA256SUMS" && fail 'checksums: the public key is summed'
rm "$sum_dir/minisign.pub"
expect 'checksums: no public key file, none published' ok 'SHA256SUMS.sig' sh -c "PATH='$tmp/fakebin':\$PATH MINISIGN_KEY=secret sh scripts/release/checksums.sh '$sum_dir' '$tmp/none.pub'"
[ ! -e "$sum_dir/minisign.pub" ] || fail 'checksums: a public key without a file'
mkdir "$tmp/emptydir"
expect 'checksums: nothing to sum' fail 'no files' sh scripts/release/checksums.sh "$tmp/emptydir"

# upload.sh: DELETE_ASSETS removes the stale signature before the unsigned sums go up (a stub curl logs the calls)
# why: upload.sh reads the API's answers with jq, which the dev box lacks (the release job installs it); a python3 stand-in answers the
# two filters upload.sh uses on the stub's canned JSON, so the test runs in the box and in CI
mkdir -p "$tmp/curlbin"
cat > "$tmp/curlbin/jq" <<'STUB'
#!/bin/sh
# usage: jq -r [--arg n NAME] FILTER, FILTER being '.id' or '.[] | select(.name == $n) | .id'
exec python3 -I -c '
import json, sys
args = sys.argv[1:]
name = args[args.index("--arg") + 2] if "--arg" in args else None
data = json.load(sys.stdin)
if args[-1] == ".id":
    print(data["id"])
else:
    for a in data:
        if a["name"] == name:
            print(a["id"])
' "$@"
STUB
cat > "$tmp/curlbin/curl" <<'STUB'
#!/bin/sh
echo "curl $*" >> "$CURL_LOG"
case "$*" in
  *"/releases/tags/"*) echo '{"id": 1}' ;;
  *"/releases/1/assets") echo '[{"id": 7, "name": "SHA256SUMS.sig"}, {"id": 8, "name": "SHA256SUMS"}]' ;;
esac
STUB
chmod +x "$tmp/curlbin/curl" "$tmp/curlbin/jq"
upload_unsigned() { PATH="$tmp/curlbin:$PATH" CURL_LOG="$tmp/curl.log" RELEASE_TOKEN=t DELETE_ASSETS=SHA256SUMS.sig sh scripts/release/upload.sh http://forge/api v1.0.0 "$sum_dir/SHA256SUMS"; }
: > "$tmp/curl.log"
expect 'upload: the stale signature is deleted' ok 'deleted SHA256SUMS.sig' upload_unsigned
grep -q 'DELETE .*/releases/1/assets/7' "$tmp/curl.log" || fail 'upload: no DELETE of the signature asset'
[ "$(grep -n 'DELETE .*assets/7' "$tmp/curl.log" | head -1 | cut -d: -f1)" -lt "$(grep -n 'attachment=' "$tmp/curl.log" | head -1 | cut -d: -f1)" ] || fail 'upload: the signature is deleted after the upload'

# sbom.sh: one file per program, named after the version, none left in the crates (a stub cargo writes what cyclonedx would)
sbomrepo=$tmp/sbomrepo
mkdir -p "$sbomrepo/crates/frontend-kde" "$sbomrepo/crates/frontend-gnome" "$sbomrepo/crates/helper" "$sbomrepo/crates/core" "$sbomrepo/stub"
# why: the stub's text is written as it is; its variables expand when it runs
# shellcheck disable=SC2016
printf '#!/bin/sh\nfor c in frontend-kde frontend-gnome helper core; do echo "{\\"bom\\":\\"$c\\"}" > "crates/$c/bom.json"; done\n' > "$sbomrepo/stub/cargo"
chmod +x "$sbomrepo/stub/cargo"
sbom() { (cd "$sbomrepo" && PATH="$sbomrepo/stub:$PATH" sh "$root/scripts/release/sbom.sh" 1.2.3-beta.1 "$sbomrepo/out"); }
expect 'sbom: the KDE frontend' ok 'usbguard-gui-kde-1.2.3-beta.1.cdx.json' sbom
expect 'sbom: the helper' ok 'usbguard-gui-helper-1.2.3-beta.1.cdx.json' sbom
grep -q '"frontend-kde"' "$sbomrepo/out/usbguard-gui-kde-1.2.3-beta.1.cdx.json" || fail 'sbom: the app file is not the app crate'"'"'s'
grep -q '"frontend-gnome"' "$sbomrepo/out/usbguard-gui-gnome-1.2.3-beta.1.cdx.json" || fail 'sbom: the GNOME file is not the GNOME crate'"'"'s'
[ -z "$(ls "$sbomrepo"/crates/*/bom.json 2>/dev/null)" ] || fail 'sbom: a bom.json is left in a crate'
# the SBOMs are a target of assets.sh, as the release names them
mkdir -p "$tmp/pkgs/sbom"
cp -r "$sbomrepo/out" "$tmp/pkgs/sbom/dist"
expect 'assets: the SBOM files are of the version' ok 'usbguard-gui-helper-1.2.3-beta.1.cdx.json' sh scripts/release/assets.sh "$tmp/pkgs" 1.2.3-beta.1 sbom
# assets.sh: every frontend's job builds the shared packages too; each file name is published once
for fe in kde gnome; do
  mkdir -p "$tmp/pkgs/arch-x86_64-$fe/dist"
  touch "$tmp/pkgs/arch-x86_64-$fe/dist/usbguard-gui-$fe-1.2.3beta.1-1-x86_64.pkg.tar.zst" \
    "$tmp/pkgs/arch-x86_64-$fe/dist/usbguard-gui-helper-1.2.3beta.1-1-x86_64.pkg.tar.zst" "$tmp/pkgs/arch-x86_64-$fe/dist/usbguard-gui-common-1.2.3beta.1-1-any.pkg.tar.zst"
done
assets=$(sh scripts/release/assets.sh "$tmp/pkgs" 1.2.3-beta.1 arch-x86_64-kde arch-x86_64-gnome)
[ "$(printf '%s\n' "$assets" | wc -l)" -eq 4 ] || fail "assets: the shared packages of two frontends must be listed once: $assets"
printf '%s\n' "$assets" | grep -q 'usbguard-gui-gnome-1.2.3beta.1' || fail "assets: the second frontend's package is missing: $assets"

# frontends.sh: every frontend (.standard.toml) and the packaged ones (packaging/package.env), and the workflows that name a frontend
# agree with them: a workflow cannot read the files, so its rust.sh and changes.sh check calls are compared with the first list and
# its package matrices (and all of release.yml) with the second
expect 'frontends: the list' ok 'kde gnome' sh scripts/frontends.sh
expect 'frontends: the packaged ones' ok 'kde gnome' sh scripts/frontends.sh --packaged
printf 'name = "x"\nfrontends = []\n' > "$tmp/empty.toml"
mkdir -p "$tmp/fe/scripts" "$tmp/fe/packaging"
cp scripts/frontends.sh "$tmp/fe/scripts/"
cp "$tmp/empty.toml" "$tmp/fe/.standard.toml"
expect 'frontends: an empty list' fail 'lists no frontends' sh "$tmp/fe/scripts/frontends.sh"
printf 'frontends = ["kde", "gnome"]\n' > "$tmp/fe/.standard.toml"
[ "$(sh "$tmp/fe/scripts/frontends.sh")" = 'kde gnome' ] || fail 'frontends: two frontends must come out as "kde gnome"'
printf 'PACKAGED_FRONTENDS=""\n' > "$tmp/fe/packaging/package.env"
expect 'frontends: none packaged' fail 'packages no frontend' sh "$tmp/fe/scripts/frontends.sh" --packaged
printf 'PACKAGED_FRONTENDS="kde cosmic"\n' > "$tmp/fe/packaging/package.env"
expect 'frontends: a packaged frontend that is not listed' fail 'does not list' sh "$tmp/fe/scripts/frontends.sh" --packaged
# checks <file>, packages <file>: the frontends a workflow names in its rust.sh and changes.sh check calls, and in its matrix
# entries ("frontend: x" and "frontend: [x, y]"), each sorted on one line; comments are left out
code() { grep -v '^ *#' "$1"; }
words() { grep -vx 'shared' | sort -u | tr '\n' ' ' | sed 's/ $//'; }
checks() { code "$1" | grep -oE '(rust\.sh|changes\.sh check) [a-z0-9-]+' | sed 's/.* //' | words; }
packages() {
  {
    code "$1" | grep -oE 'frontend: [a-z0-9-]+' | sed 's/^frontend: //'
    code "$1" | grep -oE 'frontend: \[[^]]*\]' | tr -d '[],' | tr ' ' '\n' | { grep -vx 'frontend:' || true; }
  } | words
}
sorted() { tr ' ' '\n' | sort | tr '\n' ' ' | sed 's/ $//'; }
listed=$(sh scripts/frontends.sh | sorted)
packaged=$(sh scripts/frontends.sh --packaged | sorted)
for wf in .forgejo/workflows/ci.yml .github/workflows/ci.yml; do
  named=$(checks "$wf")
  [ "$named" = "$listed" ] || fail "$wf checks the frontends \"$named\", but .standard.toml lists \"$listed\""
done
named=$(packages .forgejo/workflows/ci.yml)
[ "$named" = "$packaged" ] || fail ".forgejo/workflows/ci.yml packages the frontends \"$named\", but package.env packages \"$packaged\""
named=$(printf '%s %s\n' "$(checks .forgejo/workflows/release.yml)" "$(packages .forgejo/workflows/release.yml)" | tr ' ' '\n' | grep . | words)
[ "$named" = "$packaged" ] || fail ".forgejo/workflows/release.yml names the frontends \"$named\", but package.env packages \"$packaged\""
sed 's/frontend: kde,/frontend: gnome,/' .forgejo/workflows/ci.yml > "$tmp/wf.yml"
[ "$(packages "$tmp/wf.yml")" = 'gnome' ] || fail 'workflow check: a matrix entry of another frontend must be seen'

# frontend.sh: a frontend's identity from package.env, and an unknown one refused
# why: the script's text is single-quoted on purpose; the inner shell expands it
# shellcheck disable=SC2016
expect 'frontend: kde' ok 'usbguard-gui-kde' sh -c 'frontend=kde; . packaging/package.env; . scripts/package/frontend.sh; echo "$PACKAGE $APP_ID"'
expect 'frontend: unknown' fail 'unknown frontend nope' sh -c 'frontend=nope; . packaging/package.env; . scripts/package/frontend.sh'
# deps.sh: the catalog's package needs nothing, the Helper the tool, a frontend its toolkit and the tool
expect 'deps: common' ok '' sh scripts/package/deps.sh runtime deb common
[ -z "$(sh scripts/package/deps.sh runtime rpm common)" ] || fail 'deps: usbguard-gui-common must need nothing'
expect 'deps: helper' ok 'usbguard-dbus' sh scripts/package/deps.sh runtime rpm helper
expect 'deps: kde' ok 'kf6-kirigami' sh scripts/package/deps.sh runtime rpm kde
expect 'deps: an unknown frontend' fail 'no build dependencies' sh scripts/package/deps.sh build rpm nope

# catalog.sh: po/<lang>.po becomes <dir>/<lang>/LC_MESSAGES/<domain>.mo; no translation, no file
cat=$tmp/catalog
mkdir -p "$cat/scripts/package" "$cat/packaging" "$cat/po"
cp scripts/package/catalog.sh "$cat/scripts/package/"
cp packaging/package.env "$cat/packaging/"
expect 'catalog: none' ok '' sh "$cat/scripts/package/catalog.sh" "$cat/out"
[ ! -e "$cat/out" ] || [ -z "$(find "$cat/out" -type f)" ] || fail 'catalog: a tree with no translation must write nothing'
if command -v msgfmt >/dev/null; then
  printf 'msgid ""\nmsgstr "Content-Type: text/plain; charset=UTF-8\\n"\n\nmsgid "Allow"\nmsgstr "Permitir"\n' > "$cat/po/pt_BR.po"
  expect 'catalog: one language' ok 'pt_BR/LC_MESSAGES/usbguard-gui.mo' sh "$cat/scripts/package/catalog.sh" "$cat/out"
  [ -s "$cat/out/pt_BR/LC_MESSAGES/usbguard-gui.mo" ] || fail 'catalog: no .mo written'
fi

# desktop.sh: the desktop file a package installs names each of its three actions (ADR 0033) in pt_BR beside the English
if command -v msgfmt >/dev/null && command -v msggrep >/dev/null; then
  for fe in $(sh scripts/frontends.sh --packaged); do
    expect "desktop: $fe keeps the English" ok 'Name=Pause for 15 Minutes' sh scripts/package/desktop.sh "$fe"
    named=$(sh scripts/package/desktop.sh "$fe" | grep -c '^Name\[pt_BR\]=' || true)
    [ "$named" = 3 ] || fail "desktop: $fe names $named of its 3 actions in pt_BR"
  done
fi

# the CI images: one number for every stage (scripts/ci/image.sh refuses two), the same in ci.yml and release.yml
expect 'ci images: the box tag' ok 'localhost/usbguard-gui-ci:' sh scripts/ci/image.sh --tag
stray=$(grep -o 'localhost/usbguard-gui-ci-[a-z0-9]*:[0-9]*' .forgejo/workflows/release.yml | grep -v ":$(sh scripts/ci/image.sh --tag | sed 's/.*://')\$" || true)
[ -z "$stray" ] || fail "release.yml names a CI image of another tag than ci.yml: $stray"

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
# why: package-build and package-try run in images ci-image.sh builds, whose base is the Fedora 45 digest image.sh names
fedora=$(sh scripts/package/image.sh fedora-45 x86_64)
for containerfile in package-build package-try; do
  grep -q "^FROM $fedora\$" ".forgejo/$containerfile.Containerfile" || fail "$containerfile.Containerfile does not start FROM $fedora"
done
unpinned=$(grep -h 'image: ' .forgejo/workflows/*.yml | grep -v 'localhost/' | grep -v 'matrix.image' | grep -v '@sha256:' || true)
[ -z "$unpinned" ] || fail "a workflow image is not pinned by a digest: $unpinned"

# extract.sh reads no QML, and i18n.sh fails on words in the QML that do not come from the shared code and on a message of a
# frontend's own that is not on the allowlist (docs/frontends.md); each case is a file put into the tree for one run
if command -v xgettext >/dev/null && command -v python3 >/dev/null; then
  mkdir -p "$root/crates/zz-extract-test"
  qml=$root/crates/zz-extract-test/Zz.qml
  printf 'import QtQuick\nItem {\n    property string a: i18nc("@info", "Only in QML")\n}\n' > "$qml"
  expect 'extract: reads no QML' ok '' sh scripts/i18n/extract.sh "$tmp/out.pot"
  grep -q 'Only in QML' "$tmp/out.pot" && fail 'extract: a string of the QML is in the template'
  expect 'i18n: a translation call in QML' fail 'a translation call in QML' sh scripts/check/i18n.sh
  printf 'import QtQuick\nItem {\n    property bool on\n    property string title: on ? Words.appQuit : ""\n    property string icon: "emblem-success"\n}\n' > "$qml"
  expect 'i18n: words from the shared code pass' ok '' sh scripts/check/i18n.sh
  printf 'import QtQuick.Controls\nLabel {\n    text: "Plugged in"\n}\n' > "$qml"
  expect 'i18n: a literal title' fail 'a string in a user-visible property' sh scripts/check/i18n.sh
  printf 'import QtQuick.Controls\nLabel {\n    text: page.say("blocked")\n}\n' > "$qml"
  expect 'i18n: a sentence picked by a string key' fail 'a string in a user-visible property' sh scripts/check/i18n.sh
  printf 'import QtQuick\nItem {\n    function why() {\n        return "Not allowed";\n    }\n}\n' > "$qml"
  expect 'i18n: words outside a property' fail 'reads like words' sh scripts/check/i18n.sh
  rm -rf "$root/crates/zz-extract-test"
  mkdir -p "$root/crates/frontend-zz/src"
  printf 'fn f() {\n    let _ = tr("@info", "Zz own words");\n}\n' > "$root/crates/frontend-zz/src/lib.rs"
  expect 'i18n: a message of a frontend not on the allowlist' fail 'not on the allowlist' sh scripts/check/i18n.sh
  rm -rf "$root/crates/frontend-zz"
fi

# pseudo.sh: the pseudo-translation covers the shared code's messages, placeholders kept
if command -v msgen >/dev/null && command -v perl >/dev/null; then
  expect 'pseudo: builds' ok 'pseudo-translation' sh scripts/i18n/pseudo.sh "$tmp/pseudo"
  pseudo=$(msgunfmt --no-wrap "$tmp/pseudo/qps/LC_MESSAGES/usbguard-gui.mo" 2>&1 || true)
  # a device kind, an error, a lock-out warning, and a message whose placeholders are kept
  for want in 'msgstr "⟦Kéyböárd⟧"' 'msgstr "⟦Nöt ápplíéd: thé ÜSBGüárd sérvícé ís nöt rünníng.⟧"' \
    'msgstr "⟦Blöckíng “{device}” léávés nö kéyböárd ör möüsé' 'msgstr "⟦{kind}, álsö {also}⟧"'; do
    case $pseudo in *"$want"*) ;; *) fail "pseudo: wanted $want" ;; esac
  done
fi

# boundary.sh: passes on the tree, and fails on a copy of the workspace with one breach each: a thread and a D-Bus call in the KDE
# frontend, zbus among its dependencies, a Qt crate in a shared crate, the session in the Helper's tree, a command of the session's
# that a frontend calls and the headless scenario does not, and each GTK way around the session (gio::File, glib timeouts and tasks, ...)
if command -v cargo >/dev/null; then
  # why: the copies below are resolved offline, which needs every crate of the lock file in the registry, also those of other
  # platforms that no build here downloads (a fresh cargo cache, as on GitHub, lacks them)
  cargo fetch --locked --quiet
  expect 'boundary: the tree holds it' ok '' sh scripts/check/boundary.sh
  # a copy of the workspace with <text> added to <file> (to a manifest's [dependencies]), its lock file brought up to date
  # (offline: every crate it names is in the lock already)
  breach() {
    ws=$tmp/boundary
    rm -rf "$ws"
    mkdir -p "$ws"
    cp "$root/Cargo.toml" "$root/Cargo.lock" "$ws/"
    cp -R "$root/crates" "$ws/"
    case $1 in
      *Cargo.toml) printf '/^\\[dependencies\\]$/a\\\n%s\n' "$2" > "$tmp/breach.sed"; sed -i -f "$tmp/breach.sed" "$ws/$1" ;;
      *) printf '%s\n' "$2" >> "$ws/$1" ;;
    esac
    (cd "$ws" && cargo metadata --offline --format-version 1 >/dev/null)
  }
  breach crates/frontend-kde/src/text.rs 'pub fn spawned() { std::thread::spawn(|| {}); }'
  expect 'boundary: a thread in the frontend' fail 'a thread; the session owns the threads' sh scripts/check/boundary.sh "$ws"
  breach crates/frontend-kde/src/text.rs 'pub async fn bus() { let _ = zbus::Connection::session().await; }'
  expect 'boundary: a D-Bus call in the frontend' fail 'a D-Bus call' sh scripts/check/boundary.sh "$ws"
  for gtk in 'gio::File::for_path(p)' 'glib::timeout_add_local(d, f)' 'glib::spawn_future_local(f)' 'glib::MainContext::default().spawn_local(f)' \
    'glib::MainContext::default()\n        .spawn_local(f)' \
    'glib::user_config_dir()' 'gio::Settings::new(s)' 'gio::Notification::new(s)' 'gio::DBusConnection::new(s)'; do
    breach crates/frontend-kde/src/text.rs "$(printf 'pub fn gtk() { let _ = %b; }' "$gtk")"
    expect "boundary: $gtk in the frontend" fail 'a GTK way around the session' sh scripts/check/boundary.sh "$ws"
  done
  breach crates/frontend-kde/src/text.rs 'use gio::File;'
  expect 'boundary: gio::File imported in the frontend' fail 'a GTK way around the session' sh scripts/check/boundary.sh "$ws"
  breach crates/frontend-kde/src/text.rs 'pub fn info(i: gio::FileInfo, f: gio::SettingsBindFlags) { let _ = (i, f); }'
  expect 'boundary: gio::FileInfo is not gio::File' ok '' sh scripts/check/boundary.sh "$ws"
  breach crates/frontend-kde/Cargo.toml 'zbus.workspace = true'
  expect 'boundary: zbus in the frontend'"'"'s dependencies' fail 'usbguard-gui-kde depends on zbus' sh scripts/check/boundary.sh "$ws"
  breach crates/core/Cargo.toml 'cxx-qt.workspace = true'
  expect 'boundary: Qt in a shared crate' fail 'usbguard-gui-core has the toolkit crate cxx-qt' sh scripts/check/boundary.sh "$ws"
  breach crates/helper/Cargo.toml 'usbguard-gui-session = { path = "../session" }'
  expect 'boundary: the session in the helper' fail 'the helper depends on usbguard-gui-session' sh scripts/check/boundary.sh "$ws"
  breach crates/frontend-kde/src/text.rs 'pub fn unheard(session: &usbguard_gui_session::Session) { session.unheard(); }'
  printf 'impl Session {\n    pub fn unheard(&self) {}\n}\n' >> "$ws/crates/session/src/lib.rs"
  expect 'boundary: a command no step of the headless scenario takes' fail 'a frontend calls Session::unheard' sh scripts/check/boundary.sh "$ws"
  mkdir -p "$ws/crates/frontend-headless/tests/scenario"
  printf 'fn hears(app: &Frontend) {\n    app.ui\n        .session()\n        .unheard();\n}\n' >> "$ws/crates/frontend-headless/tests/scenario/main.rs"
  expect 'boundary: the scenario takes the step' ok '' sh scripts/check/boundary.sh "$ws"
  find "$ws/crates/session/src" -type f -name '*.rs' -exec sed -i 's/^impl Session {/impl  Session {/' {} +
  expect 'boundary: no command of the session found' fail "no command of the session's found" sh scripts/check/boundary.sh "$ws"
fi

[ "$fails" = 0 ] || { echo "$fails script checks failed" >&2; exit 1; }
echo "script checks passed"
