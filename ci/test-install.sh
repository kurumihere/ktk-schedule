#!/usr/bin/env bash
set -euo pipefail

root=$(mktemp -d)
cleanup() {
  if [[ -f $root/pid ]]; then
    kill "$(cat "$root/pid")" 2>/dev/null || true
  fi
  rm -rf -- "$root"
}
trap cleanup EXIT

# Keep all production paths inside the fixture, including the deployment lock.
sed -E "s#/(opt|etc|var|run)/#$root/\\1/#g" deploy/install-release.sh > "$root/install.sh"
export root
mkdir -p "$root"/{opt/ktk-schedule/prod,etc/ktk-schedule/prod,var/lib/ktk-schedule/prod,run/lock}
touch "$root/etc/ktk-schedule/prod/bot.env"
binary="$root/opt/ktk-schedule/prod/ktk-schedule"
database="$root/var/lib/ktk-schedule/prod/bot.sqlite3"
export binary database
cp /usr/bin/true "$binary"
sqlite3 "$database" 'CREATE TABLE events(id INTEGER); INSERT INTO events VALUES(1);'

# Run the actual installer without privileged accounts or a system bus.
chown() { :; }
install() {
  if [[ $1 == -d ]]; then
    mkdir -p "${!#}"
  else
    command install "$@"
  fi
}
runuser() { shift 3; "$@"; }
systemd-run() { [[ $scenario != rehearsal ]]; }
sleep() { :; }
systemctl() {
  case "$1" in
    stop)
      if [[ -f $root/pid ]]; then
        kill "$(cat "$root/pid")"
        rm "$root/pid"
      fi ;;
    start)
      if cmp -s "$binary" /usr/bin/true; then
        touch "$root/restarted"
        return
      fi
      flock -n -s -E 42 "$binary" true && return 1
      [[ $? == 42 ]]
      sqlite3 "$database" 'INSERT INTO events VALUES(2);'
      "$binary" 60 8<&- 9>&- >/dev/null 2>&1 &
      echo "$!" > "$root/pid"
      for _ in {1..100}; do
        if [[ /proc/$!/exe -ef $binary ]]; then return; fi
        command sleep 0.01
      done
      return 1 ;;
    is-active) return 0 ;;
    show)
      case "$4" in
        MainPID) cat "$root/pid" ;;
        NRestarts) if [[ $scenario == rollback ]]; then echo 1; else echo 0; fi ;;
        *) return 1 ;;
      esac ;;
    *) return 1 ;;
  esac
}
export -f chown install runuser systemd-run sleep systemctl
for scenario in rehearsal rollback success; do
  status=0
  scenario=$scenario bash "$root/install.sh" /usr/bin/sleep || status=$?
  if [[ $scenario == success ]]; then
    [[ $status == 0 ]]
    cmp "$binary" /usr/bin/sleep
    flock -n -s "$binary" true
    [[ $(sqlite3 "$database" 'SELECT count(*) FROM events') == 2 ]]
  else
    [[ $status != 0 ]]
    cmp "$binary" /usr/bin/true
    [[ $(sqlite3 "$database" 'SELECT id FROM events') == 1 ]]
    if [[ $scenario == rollback ]]; then
      [[ -f $root/restarted ]]
    else
      [[ ! -f $root/restarted ]]
    fi
  fi
  echo "Passed: $scenario"
done
