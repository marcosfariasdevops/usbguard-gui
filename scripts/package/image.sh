#!/bin/sh
# Prints the container image for a distro target and architecture, or with --platform the podman platform of an
# architecture. One list, for scripts/package/run.sh, smoke.sh and the release workflow.
# sh scripts/package/image.sh <target> <arch>  |  sh scripts/package/image.sh --platform <arch>
set -eu
platform() {
  case $1 in
    x86_64) echo linux/amd64 ;;
    aarch64) echo linux/arm64 ;;
    riscv64) echo linux/riscv64 ;;
    *) echo "unknown architecture $1" >&2; exit 2 ;;
  esac
}
if [ "$1" = --platform ]; then platform "$2"; exit 0; fi
platform "$2" >/dev/null
case $1-$2 in
  fedora-45-riscv64) echo "Fedora publishes no riscv64 image" >&2; exit 1 ;;
  fedora-45-*) echo registry.fedoraproject.org/fedora:45 ;;
  debian-13-*) echo docker.io/library/debian:trixie ;;
  ubuntu-26.04-*) echo docker.io/library/ubuntu:26.04 ;;
  arch-x86_64) echo docker.io/library/archlinux:latest ;;
  # why: Arch Linux ARM and Arch RISC-V publish no official image; this one builds both from their repositories
  arch-*) echo docker.io/menci/archlinuxarm:latest ;;
  *) echo "unknown target $1 (fedora-45, debian-13, ubuntu-26.04 or arch)" >&2; exit 2 ;;
esac
