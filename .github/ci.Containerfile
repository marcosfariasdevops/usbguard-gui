# why: one file, one stage per image (ADR 0024), so the CI jobs and the dev toolbox (scripts/dev/box) run the same tools:
# - base: no Qt and no GTK. The shared crates, the Helper and the headless frontend build and are tested here, and every check that
#   needs no toolkit runs here, so the image itself holds the frontend boundary.
# - kde: base with Qt and Kirigami, where the KDE frontend's job runs. A new frontend is a stage FROM base.
# - gnome: base with GTK 4, libadwaita and blueprint-compiler, where the GNOME frontend's job runs (ADR 0030).
# - box: the last stage, built from every frontend's stage, the dev toolbox's; it keeps running everything.
# .github/workflows/ci.yml builds the stage each job runs in, with GitHub's layer cache; scripts/ci/image.sh builds the box under a tag
# that is this file's hash (localhost/usbguard-gui-ci:<hash>).
# why: pinned by digest, so the CI image (and GitHub's rebuild of it) does not drift; to take a newer base, look up the digest of the
# tag (skopeo inspect --format '{{.Digest}}' docker://registry.fedoraproject.org/fedora-toolbox:45) and replace it here
FROM registry.fedoraproject.org/fedora-toolbox:45@sha256:d408ac24e4ebeae03bd842b9714782d5419201119f83f089a5bfe119cc6db672 AS base
# why: a pipe in a RUN fails when any command in it fails, not only the last (hadolint DL4006)
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
# Qt and gettext handle UTF-8 catalogs and UI text; the container must not run them in the ASCII C locale.
ENV LANG=C.UTF-8
# why: gitleaks, and the lint of scripts/check/lint.sh: ShellCheck, hadolint and codespell from the distro
RUN dnf install -y --setopt=install_weak_deps=False git gitleaks ShellCheck hadolint codespell python3-pip curl && dnf clean all
# why: actionlint (a release binary, checked against its sha256) and zizmor (a wheel, pinned with its hash) are not packaged
RUN curl -fsSL -o /tmp/actionlint.tar.gz https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
 && echo '8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8  /tmp/actionlint.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/actionlint.tar.gz -C /usr/local/bin actionlint && rm /tmp/actionlint.tar.gz \
 && echo 'zizmor==1.33.1 --hash=sha256:49eb92a95347e7da58c3123e4d5b297dbb6fe8ecc328e9db68df14c08e25e151' \
      | pip install --quiet --no-cache-dir --no-deps --break-system-packages --require-hashes -r /dev/stdin
# why: reuse lints the licensing of every tracked file against REUSE.toml (scripts/check/reuse.sh); the version is pinned, a newer release can change what it reports
RUN dnf install -y --setopt=install_weak_deps=False reuse-6.3.0 && dnf clean all
RUN dnf install -y --setopt=install_weak_deps=False rust cargo clippy rustfmt gcc mold && dnf clean all
# why: gettext (xgettext for scripts/i18n/extract.sh, msgfmt for scripts/package/catalog.sh) for the translatable strings, see ADR 0026
RUN dnf install -y --setopt=install_weak_deps=False gettext && dnf clean all
# why: line coverage of crates/core (scripts/check/coverage.sh, see docs/testing.md). cargo-llvm-cov is not packaged: a release binary, checked
# against its sha256; llvm gives it llvm-cov and llvm-profdata (LLVM_COV, LLVM_PROFDATA in the env point it at them). cargo-cyclonedx
# (packaged) writes the SBOM of a release
RUN dnf install -y --setopt=install_weak_deps=False llvm cargo-cyclonedx \
 && curl -fsSL -o /tmp/llvm-cov.tar.gz https://github.com/taiki-e/cargo-llvm-cov/releases/download/v0.9.2/cargo-llvm-cov-x86_64-unknown-linux-gnu.tar.gz \
 && echo '1e0ed5c64f11e9217f7b9d7c776b3125eab26f27d49313919c909881a2fc7cff  /tmp/llvm-cov.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/llvm-cov.tar.gz -C /usr/local/bin cargo-llvm-cov && rm /tmp/llvm-cov.tar.gz && dnf clean all
ENV LLVM_COV=/usr/bin/llvm-cov LLVM_PROFDATA=/usr/bin/llvm-profdata
# why: cargo deny (deny.toml, a CI step) audits the crates for advisories, licences and sources
RUN dnf install -y --setopt=install_weak_deps=False cargo-deny && dnf clean all
# why: the Flathub build, see ADR 0003. flatpak-builder runs the manifest, appstream and desktop-file-utils validate the
# metainfo and desktop file, and flatpak-builder-lint is Flathub's own linter (a pinned commit, newer than v3.0.0, which
# does not work with appstream 1.1; its dependencies come from dnf and pip, with a hash on the pip one). The cargo
# generator is pinned to a flatpak-builder-tools commit and checked against its hash, since
# scripts/package/cargo-sources.sh runs it on Cargo.lock.
RUN dnf install -y --setopt=install_weak_deps=False flatpak-builder appstream desktop-file-utils ostree python3-pip curl \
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
# why: a private bus for core's tests of the background name (crates/core/src/desktop/background/tests.rs) and of a
# daemon that must not be activated (crates/core/src/daemon/dbus/bus_tests.rs), and for scripts/package/screenshots.sh
RUN dnf install -y --setopt=install_weak_deps=False dbus-daemon && dnf clean all

FROM base AS kde
# why: ccache keeps the C++ objects of cxx-qt's build script between CI runs (ADR 0037)
RUN dnf install -y --setopt=install_weak_deps=False gcc-c++ ccache \
      qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel kf6-qqc2-desktop-style mesa-dri-drivers \
 && dnf clean all
# why: the KDE platform theme, so the app run in the box (scripts/dev/box cargo run) gets the desktop's colour scheme and style
RUN dnf install -y --setopt=install_weak_deps=False plasma-integration && dnf clean all
# Union is only a CI/dev-box dependency, not a runtime requirement of the distributed app.
RUN dnf install -y --setopt=install_weak_deps=False plasma-union && dnf clean all
# Qt/Kirigami text controls use Sonnet; the isolated English fixture needs a working speller and dictionary.
RUN dnf install -y --setopt=install_weak_deps=False kf6-sonnet-hunspell hunspell-en-US && dnf clean all
# Plasma integration registers host apps with the desktop portal; provide the actual session service in CI.
RUN dnf install -y --setopt=install_weak_deps=False xdg-desktop-portal xdg-desktop-portal-kde dbus-tools && dnf clean all
# why: Breeze Dark (/usr/share/color-schemes/BreezeDark.colors), the colour scheme scripts/package/screenshots.sh takes them in
RUN dnf install -y --setopt=install_weak_deps=False plasma-breeze-common && dnf clean all
# why: a virtual X display, input and a grab for scripts/package/screenshots.sh
RUN dnf install -y --setopt=install_weak_deps=False xorg-x11-server-Xvfb xdotool ImageMagick && dnf clean all
# Read the rendered labels and rule text in the strict UI fixture without app-specific test APIs.
RUN dnf install -y --setopt=install_weak_deps=False tesseract tesseract-langpack-eng && dnf clean all

FROM base AS gnome
# why: the GNOME frontend (ADR 0030): GTK 4 and libadwaita to link, blueprint-compiler for its .blp files (the build and
# scripts/check/blueprint.sh), glib2-devel for glib-compile-resources; Xvfb and Mesa so its tests create its windows under a display
RUN dnf install -y --setopt=install_weak_deps=False gtk4-devel libadwaita-devel blueprint-compiler glib2-devel \
      xorg-x11-server-Xvfb mesa-dri-drivers \
 && dnf clean all

# why: the dev toolbox, built from every frontend's stage: each new frontend's toolkit is installed here too
FROM kde AS box
# why: the gnome stage's packages, the GNOME frontend's toolkit
RUN dnf install -y --setopt=install_weak_deps=False gtk4-devel libadwaita-devel blueprint-compiler glib2-devel \
      xorg-x11-server-Xvfb mesa-dri-drivers \
 && dnf clean all
