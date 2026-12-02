# why: one image for the CI job and the dev toolbox (scripts/dev/box), so both run the same tools.
# scripts/ci/image.sh builds it on the runner's host; bump the image tag in .forgejo/workflows/ci.yml with any change here.
# standard:begin base
FROM registry.fedoraproject.org/fedora-toolbox:45
RUN dnf install -y --setopt=install_weak_deps=False git gitleaks && dnf clean all
# standard:end base
# standard:begin rust-kirigami
RUN dnf install -y --setopt=install_weak_deps=False rust cargo clippy rustfmt gcc-c++ mold \
      qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel kf6-qqc2-desktop-style mesa-dri-drivers \
 && dnf clean all
# standard:end rust-kirigami
# why: ki18n (headers, to link KLocalization) and gettext (xgettext, scripts/i18n/extract.sh) for the translatable strings, see ADR 0006
RUN dnf install -y --setopt=install_weak_deps=False kf6-ki18n-devel gettext && dnf clean all
# why: cargo deny (deny.toml, a CI step) audits the crates for advisories, licences and sources
RUN dnf install -y --setopt=install_weak_deps=False cargo-deny && dnf clean all
# why: the KDE platform theme, so the app run in the box (scripts/dev/box cargo run) gets the desktop's colour scheme and style
RUN dnf install -y --setopt=install_weak_deps=False plasma-integration && dnf clean all
# why: Breeze Dark (/usr/share/color-schemes/BreezeDark.colors), the colour scheme scripts/package/screenshots.sh takes them in
RUN dnf install -y --setopt=install_weak_deps=False plasma-breeze-common && dnf clean all
# why: the Flathub build, see ADR 0003. flatpak-builder runs the manifest, appstream and desktop-file-utils validate the
# metainfo and desktop file, and flatpak-builder-lint is Flathub's own linter (a pinned commit, newer than v3.0.0, which
# does not work with appstream 1.1; its dependencies come from dnf and pip, with a hash on the pip one). The cargo
# generator is pinned to a flatpak-builder-tools commit and checked against its hash, since
# scripts/package/cargo-sources.sh runs it on Cargo.lock. Xvfb, xdotool, ImageMagick and dbus-daemon are for
# scripts/package/screenshots.sh.
RUN dnf install -y --setopt=install_weak_deps=False flatpak-builder appstream desktop-file-utils ostree python3-pip curl \
      xorg-x11-server-Xvfb xdotool ImageMagick dbus-daemon \
      python3-aiohttp python3-tomlkit python3-gobject python3-pyyaml python3-jsonschema python3-requests \
      python3-lxml python3-requests-cache python3-ruamel-yaml \
 && echo 'publicsuffixlist==1.1.2.20261201 --hash=sha256:8ffd77cbb958ce6746015d8756a1506ade52affc5fd7a06959a3c71c15d9c0b0' \
      | pip install --quiet --no-cache-dir --no-deps --break-system-packages --require-hashes -r /dev/stdin \
 && pip install --quiet --no-cache-dir --no-deps --break-system-packages \
      "git+https://github.com/flathub-infra/flatpak-builder-lint@46aac15c31e6290fc1b578ae9d40f93ae563336f" \
 && curl -fsSL -o /usr/local/bin/flatpak-cargo-generator \
      https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/9d86d336a39b9af38b86f114b6ce5820fe260f91/cargo/flatpak-cargo-generator.py \
 && echo '0a2db6be87d75910facef28ab46d4d6460802e8419ab850d0caa6a364d26b380  /usr/local/bin/flatpak-cargo-generator' | sha256sum -c - \
 && chmod +x /usr/local/bin/flatpak-cargo-generator && dnf clean all
