#!/usr/bin/env bash
set -euo pipefail

commit=${SSH_ORIGINAL_COMMAND:-}
[[ $commit =~ ^[0-9a-f]{40}$ ]] || { echo "Expected a commit SHA" >&2; exit 64; }

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
git -C "$work" init --quiet
git -C "$work" fetch --quiet --depth=1 https://github.com/kurumihere/ktk-schedule.git refs/heads/master
if [[ $(git -C "$work" rev-parse FETCH_HEAD) != "$commit" ]]; then
  echo "Deployment requires the current master commit" >&2
  exit 65
fi

git -C "$work" show "$commit:deploy/install-release.sh" > "$work/install-release.sh"
# Limit the binary upload to 64 MiB.
(ulimit -f 65536; cat > "$work/ktk-schedule")
[[ -s $work/ktk-schedule ]]
bash "$work/install-release.sh" "$work/ktk-schedule"
