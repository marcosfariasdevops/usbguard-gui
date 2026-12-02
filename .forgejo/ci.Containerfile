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
# why: the KDE platform theme, so the app run in the box (scripts/dev/box cargo run) gets the desktop's colour scheme and style
RUN dnf install -y --setopt=install_weak_deps=False plasma-integration && dnf clean all
