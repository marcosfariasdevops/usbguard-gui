# why: CI's package-build job of a frontend runs scripts/package/build.sh in this image, so it does not install ~270 build packages on every
# run. Fedora 45 is the one target CI builds; the base is pinned by digest. package-try runs in its own image (package-try.Containerfile),
# the release builds on the bare distro images. scripts/package/ci-image.sh <frontend> builds one image per frontend, with its package-try
# image, from the list scripts/package/deps.sh prints for it; CI builds both on every run, and build.sh fails on an image built from
# another list. ccache, beside git, is the job's: it keeps the bridge's C++ objects between runs (ADR 0037).
FROM registry.fedoraproject.org/fedora:45@sha256:cb7fd37191c41f7585538a46eb16ebd54b22196bddc02c9820dbcc837578ffc9
ARG BUILD_DEPS
# why: rpm-build pulls selinux-policy-targeted, whose %posttrans fails in an unprivileged container, so its closure installs without
# scriptlets first (the same two steps as scripts/package/build.sh)
RUN dnf install -y -q --setopt=install_weak_deps=False --setopt=tsflags=noscripts rpm-build \
 && dnf install -y -q --setopt=install_weak_deps=False git ccache $BUILD_DEPS \
 && dnf clean all
# why: the list as deps.sh prints it (one line), which build.sh compares with the current one
RUN mkdir -p /usr/local/share/usbguard-gui && echo $BUILD_DEPS > /usr/local/share/usbguard-gui/build-deps
