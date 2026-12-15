#!/usr/bin/env bash
set -euo pipefail

image=docker.io/library/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

printf 'Building ktk-schedule on %s as %s\n' "$(uname -n)" "$(id -un)" >&2
revision=$(git rev-parse --short=7 HEAD)
tar -cf - . | docker run -e KTK_BUILD_REVISION="$revision" --rm -i --platform linux/amd64 "$image" sh -ec '
  mkdir /src
  tar -xf - -C /src
  cd /src
  apt-get update -qq >&2
  apt-get install -y --no-install-recommends build-essential cmake ca-certificates >&2
  chown -R "$1:$2" /src
  HOME=/src RUSTUP_TOOLCHAIN=1.100.1 \
    setpriv --reuid "$1" --regid "$2" --clear-groups cargo build --locked --release >&2
  cat target/release/ktk-schedule
' _ "$(id -u)" "$(id -g)" > "$stage/ktk-schedule"
chmod 755 "$stage/ktk-schedule"
"$stage/ktk-schedule" --version >&2

cp deploy/install-release.sh "$stage/"
tar -C "$stage" -cf - install-release.sh ktk-schedule
