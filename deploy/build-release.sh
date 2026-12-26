#!/usr/bin/env bash
set -euo pipefail

[[ $# == 0 || ( $# == 1 && $1 == --binary ) ]] || exit 64
image=docker.io/library/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

printf 'Building ktk-schedule on %s as %s\n' "$(uname -n)" "$(id -un)" >&2
commit=$(git rev-parse HEAD)
revision=$(git rev-parse --short=7 "$commit")
git archive "$commit" -- Cargo.toml Cargo.lock rust-toolchain.toml build.rs .env.example src migrations |
  docker run -e KTK_BUILD_REVISION="$revision" --rm -i --platform linux/amd64 "$image" sh -ec '
  mkdir /src
  tar -xf - -C /src
  cd /src
  apt-get update -qq >&2
  apt-get install -y --no-install-recommends build-essential cmake ca-certificates >&2
  toolchain=$(grep "^channel =" rust-toolchain.toml | cut -d\" -f2)
  test -n "$toolchain"
  rustup toolchain install "$toolchain" --profile minimal --no-self-update >&2
  chown -R "$1:$2" /src
  HOME=/src RUSTUP_TOOLCHAIN="$toolchain" \
    setpriv --reuid "$1" --regid "$2" --clear-groups cargo build --locked --release >&2
  cat target/release/ktk-schedule
' _ "$(id -u)" "$(id -g)" > "$stage/ktk-schedule"
chmod 755 "$stage/ktk-schedule"
version=$("$stage/ktk-schedule" --version)
printf '%s\n' "$version" >&2
[[ $version == "ktk-schedule "*" ($revision)" ]] || exit 1

if [[ ${1:-} == --binary ]]; then
  cat "$stage/ktk-schedule"
  exit 0
fi

git show "$commit:deploy/install-release.sh" > "$stage/install-release.sh"
tar -C "$stage" -cf - install-release.sh ktk-schedule
