#!/usr/bin/env bash
set -euo pipefail

case ${1:-} in
  build|test|prod) target=$1 ;;
  *) echo "usage: $0 build|test|prod" >&2; exit 64 ;;
esac
[[ $# == 1 ]] || exit 64

cd "$(dirname "$(readlink -f "$0")")"
commit=$(git rev-parse --verify HEAD)
image=docker.io/library/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578
engine=${CONTAINER_ENGINE:-podman}
host=${DEPLOY_HOST:-vps}
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

printf 'Building ktk-schedule from %s\n' "$commit"
git archive "$commit" | "$engine" run --rm -i --platform linux/amd64 "$image" sh -ec '
  mkdir /src
  tar -xf - -C /src
  cd /src
  apt-get update -qq >&2
  apt-get install -y --no-install-recommends build-essential cmake ca-certificates >&2
  cargo build --locked --release
  cat target/release/ktk-schedule
' > "$stage/ktk-schedule"
chmod 755 "$stage/ktk-schedule"
"$stage/ktk-schedule" --version

if [[ $target == build ]]; then
  exit
fi

git show "$commit:deploy/install-release.sh" > "$stage/install-release.sh"
tar -C "$stage" -cf - install-release.sh ktk-schedule |
  ssh -o BatchMode=yes "$host" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xf - -C \"\$stage\"
    bash \"\$stage/install-release.sh\" $target \"\$stage/ktk-schedule\""
