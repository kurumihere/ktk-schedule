#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || $1 != prod ]]; then
  echo "usage: $0 prod" >&2
  exit 64
fi

cd "$(dirname "$(readlink -f "$0")")"
commit=$(git rev-parse --verify HEAD)
builder=${BUILD_HOST:-server}
host=${DEPLOY_HOST:-vps}

printf 'Using local commit %s\n' "$commit"
git archive "$commit" |
  ssh -aT -o BatchMode=yes "$builder" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xmf - -C \"\$stage\"
    cd \"\$stage\"
    bash deploy/build-release.sh" |
  ssh -aT -o BatchMode=yes "$host" "set -eu
    stage=\$(mktemp -d)
    trap 'rm -rf -- \"\$stage\"' EXIT
    tar -xmf - -C \"\$stage\"
    bash \"\$stage/install-release.sh\" \"\$stage/ktk-schedule\""
