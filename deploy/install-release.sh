#!/usr/bin/env bash
set -euo pipefail

artifact=$1
unit="ktk-schedule@prod.service"
bin="/opt/ktk-schedule/prod/ktk-schedule"
conf="/etc/ktk-schedule/prod"
state="/var/lib/ktk-schedule/prod"
db="$state/bot.sqlite3"
backups="/var/backups/ktk-schedule/prod"

umask 077
exec 9>/run/lock/ktk-schedule-deploy.lock
flock -w 300 9

[[ -x $bin && -f $conf/bot.env && -d $state ]]
install -d -m 0700 -o ktk-schedule -g ktk-schedule "$backups"
stage=$(mktemp -d "$(dirname "$bin")/.deploy.XXXXXXXX")
chmod 0755 "$stage"
work=$(mktemp -d "$state/.rehearsal.XXXXXXXX")
chown ktk-schedule:ktk-schedule "$work"
trap 'rm -rf -- "$stage" "$work"' EXIT
as_bot() { runuser -u ktk-schedule -- "$@"; }

install -m 0755 "$artifact" "$stage/ktk-schedule"
version=$(as_bot "$stage/ktk-schedule" --version)
printf '%s\n' "$version"
if [[ -n ${SSH_ORIGINAL_COMMAND:-} ]]; then
  [[ $SSH_ORIGINAL_COMMAND =~ ^[0-9a-f]{40}$ ]] || exit 64
  revision=${SSH_ORIGINAL_COMMAND:0:7}
  [[ $version == "ktk-schedule "*" ($revision)" ]] || {
    echo "Binary revision does not match the requested release" >&2
    exit 1
  }
fi

if [[ -f $db ]]; then
  as_bot sqlite3 "$db" ".backup '$work/bot.sqlite3'"
fi
systemd-run --quiet --wait --pipe --collect \
  --uid=ktk-schedule --gid=ktk-schedule \
  --property=EnvironmentFile="$conf/bot.env" \
  --property=LoadCredentialEncrypted="bot_token:$conf/bot_token.cred" \
  --property=LoadCredentialEncrypted="credentials_secret:$conf/credentials_secret.cred" \
  --property=PrivateTmp=yes --property=ProtectSystem=strict --property=ProtectHome=yes \
  --property=ReadWritePaths="$work" \
  -- /usr/bin/env DATABASE_PATH="$work/bot.sqlite3" "$stage/ktk-schedule" --check

was_active=no
if systemctl is-active --quiet "$unit"; then
  was_active=yes
fi
backup=
rollback() {
  local result=$?
  trap - EXIT INT TERM
  if (( result != 0 )); then
    printf 'Deployment failed for %s. Rolling back.\n' "$unit" >&2
    if systemctl stop "$unit"; then
      if [[ -f $stage/previous ]]; then
        mv -Tf "$stage/previous" "$bin"
        if [[ -n $backup ]]; then
          rm -f -- "$db-wal" "$db-shm"
          as_bot cp -- "$backup" "$db"
        else
          rm -f -- "$db" "$db-wal" "$db-shm"
        fi
      fi
      if [[ $was_active == yes ]]; then
        systemctl start "$unit"
      fi
    fi
  fi
  rm -rf -- "$stage" "$work"
  exit "$result"
}

trap rollback EXIT
trap 'exit 1' INT TERM
systemctl stop "$unit"
if [[ -f $db ]]; then
  snapshot=$(as_bot mktemp "$backups/pre-deploy.XXXXXXXX.sqlite3")
  if ! as_bot sqlite3 -bail "$db" ".backup '$snapshot'" ||
     [[ $(as_bot sqlite3 -bail -readonly "file:$snapshot?immutable=1" 'PRAGMA integrity_check; PRAGMA foreign_key_check;') != ok ]]; then
    rm -f -- "$snapshot"
    exit 1
  fi
  backup=$snapshot
fi
cp -p -- "$bin" "$stage/saved"
mv -T "$stage/saved" "$stage/previous"
# Hold the new executable locked until the rollback window closes.
exec 8<"$stage/ktk-schedule"
flock -x 8
mv -Tf "$stage/ktk-schedule" "$bin"
systemctl start "$unit"
# Type=notify waits for READY=1. Verify the same process stays ready.
pid=$(systemctl show "$unit" -p MainPID --value)
[[ $pid =~ ^[1-9][0-9]*$ && /proc/$pid/exe -ef $bin ]]
for _ in {1..15}; do
  sleep 1
  systemctl is-active --quiet "$unit"
  [[ $(systemctl show "$unit" -p MainPID --value) == "$pid" ]]
done
[[ $(systemctl show "$unit" -p NRestarts --value) == 0 ]]
trap - EXIT INT TERM
exec 8<&-
rm -rf -- "$stage" "$work"
if [[ -n $backup ]]; then
  # The child shell expands its own positional arguments.
  # shellcheck disable=SC2016
  as_bot bash -euo pipefail -c '
    cd "$1"
    find . -maxdepth 1 -type f -name "pre-deploy.????????.sqlite3" -printf "%T@ %p\0" |
      sort -zrn | tail -z -n +15 | cut -z -d " " -f 2- | xargs -0r rm -f --
  ' _ "$backups" || printf 'Could not prune old deployment snapshots\n' >&2
fi
printf '%s is active\n' "$unit"
