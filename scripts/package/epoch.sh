#!/bin/sh
# Prints SOURCE_DATE_EPOCH for a package build: the one in the environment, else the commit date of HEAD. Every timestamp a build
# stamps into a package (the rpm build time, a file's mtime, the build date of an Arch package, what Qt's rcc embeds) is this, so two
# builds of one commit agree (ADR 0031).
# sh scripts/package/epoch.sh
set -eu
cd "$(dirname "$0")/../.."
# why: the source is mounted into a container as another owner than the one running in it, which git refuses without this
[ -z "${SOURCE_DATE_EPOCH:-}" ] || { echo "$SOURCE_DATE_EPOCH"; exit 0; }
git -c safe.directory='*' log -1 --format=%ct
