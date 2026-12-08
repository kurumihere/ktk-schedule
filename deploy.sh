#!/usr/bin/env bash
set -euo pipefail

case ${1:-} in
  build|test|prod) target=$1 ;;
  *) echo "usage: $0 build|test|prod" >&2; exit 64 ;;
esac
[[ $# == 1 ]] || exit 64

cd "$(dirname "$(readlink -f "$0")")"
commit=$(git rev-parse --verify HEAD)
builder=${BUILD_HOST:-server}
host=${DEPLOY_HOST:-vps}

build() {
  local mode=$1
  git archive "$commit" | ssh -aT -o BatchMode=yes "$builder" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xmf - -C \"\$stage\"
    cd \"\$stage\"
    bash deploy/build-release.sh $mode"
}

printf 'Using local commit %s\n' "$commit"
if [[ $target == build ]]; then
  build check
  exit
fi

build package |
  ssh -aT -o BatchMode=yes "$host" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xmf - -C \"\$stage\"
    bash \"\$stage/install-release.sh\" $target \"\$stage/ktk-schedule\""
