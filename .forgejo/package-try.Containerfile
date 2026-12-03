# why: CI's package-try job of a frontend installs the packages package-build made and starts the app here (ADR 0027), so it does not
# download Qt, Kirigami and the rest on every run (one run hung in dnf until its timeout). The image holds Fedora 45 with exactly the
# runtime dependencies scripts/package/deps.sh declares for the frontend's, the Helper's and the catalog's packages, and git and
# util-linux (runuser) for the job; try.sh installs the packages from it with no repository enabled, and fails when the list changed
# without a rebuild. A dependency the packages need and deps.sh forgets is in neither, so the try still fails on it. The base is the
# Fedora 45 digest scripts/package/image.sh names. scripts/package/ci-image.sh <frontend> builds one image per frontend, with its package-build image and under the same number, on the
# runner's host; bump the frontend's tag in .forgejo/workflows/ci.yml with any change to this file or to deps.sh's runtime lists.
FROM registry.fedoraproject.org/fedora:45@sha256:cb7fd37191c41f7585538a46eb16ebd54b22196bddc02c9820dbcc837578ffc9
# why: the list as deps.sh prints it, one entry per line (an entry may hold a version: "usbguard >= 1.1.2"), which try.sh compares
# with the current one; dnf takes the package names
ARG RUNTIME_DEPS
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
RUN printf '%s\n' "$RUNTIME_DEPS" | sed 's/ .*//; /^$/d' | sort -u \
      | xargs dnf install -y -q --setopt=install_weak_deps=False git util-linux \
 && dnf clean all \
 && mkdir -p /usr/local/share/usbguard-gui && printf '%s\n' "$RUNTIME_DEPS" > /usr/local/share/usbguard-gui/runtime-deps
