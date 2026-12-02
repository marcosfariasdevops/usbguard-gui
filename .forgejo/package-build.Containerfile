# why: CI's package-build job runs scripts/package/build.sh in this image, so it does not install ~270 build packages on every run. Fedora 45 is
# the one target CI builds; the base is pinned by digest. package-try and the release builds stay on the bare distro images (a runtime
# dependency the package forgets must fail there). scripts/package/ci-image.sh builds it on the runner's host with the list
# scripts/package/deps.sh prints, and build.sh fails when that list changes without a rebuild: bump the tag in .forgejo/workflows/ci.yml.
FROM registry.fedoraproject.org/fedora:45@sha256:e45cc3250bf26af66b6a0a7b357c6618b693280d90fde22324151a5a7dba9a36
ARG BUILD_DEPS
# why: rpm-build pulls selinux-policy-targeted, whose %posttrans fails in an unprivileged container, so its closure installs without
# scriptlets first (the same two steps as scripts/package/build.sh)
RUN dnf install -y -q --setopt=install_weak_deps=False --setopt=tsflags=noscripts rpm-build \
 && dnf install -y -q --setopt=install_weak_deps=False git $BUILD_DEPS \
 && dnf clean all
# why: the list as deps.sh prints it (one line), which build.sh compares with the current one
RUN mkdir -p /usr/local/share/usbguard-gui && echo $BUILD_DEPS > /usr/local/share/usbguard-gui/build-deps
