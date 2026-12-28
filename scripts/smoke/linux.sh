#!/usr/bin/env bash
# Smoke test of the Ubuntu installer (brief ALG-10 rule B6), run by the Installers workflow on a fresh GitHub machine
# after "apt install" of the .deb, inside a D-Bus session (for the system key store) and a virtual screen:
#
#   dbus-run-session -- xvfb-run -a scripts/smoke/linux.sh
#
# It starts the installed app twice. At the first start the app must write its settings, create its own database,
# start it and say it runs on it (PostgreSQL of the pinned version on 127.0.0.1). Opened again while it runs, no second
# copy may start and the running one must go on (brief ALG-21). SIGTERM, which the system sends at shut-down, must stop
# the app in order, and its database with it. The second start must start the same database again, without creating
# another one. Any failure prints the app's log and output and the database's logs.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../postgresql/postgresql.env
. "$here/../postgresql/postgresql.env"
program=/usr/bin/AlgoTrade
pg_ctl=/usr/lib/AlgoTrade/postgresql/bin/pg_ctl
data="${XDG_DATA_HOME:-$HOME/.local/share}/AlgoTrade"
output="$(mktemp)"
app=

fail() {
  echo "::error::$*"
  echo "--- app log"
  cat "$data"/logs/app.*.log 2> /dev/null || true
  echo "--- app output"
  cat "$output" || true
  echo "--- database logs"
  tail -n 40 "$data"/logs/database/* 2> /dev/null || true
  [ -n "$app" ] && kill -KILL "$app" 2> /dev/null
  exit 1
}

# How many lines of the app log carry the event.
count() {
  cat "$data"/logs/app.*.log 2> /dev/null | grep -c "\"event\":\"$1\"" || true
}

# Waits until the app log holds the wanted number of lines with the event.
wait_for() {
  local event=$1 wanted=$2 seconds=$3
  for _ in $(seq "$seconds"); do
    [ "$(count "$event")" -ge "$wanted" ] && return 0
    kill -0 "$app" 2> /dev/null || fail "the app ended before its log said $event"
    sleep 1
  done
  fail "the app log has no $event (number $wanted) after $seconds s"
}

start_app() {
  "$program" >> "$output" 2>&1 &
  app=$!
}

# SIGTERM, then waits for the app to end.
stop_app() {
  kill -TERM "$app"
  for _ in $(seq 60); do
    if ! kill -0 "$app" 2> /dev/null; then
      wait "$app" || true
      return 0
    fi
    sleep 1
  done
  fail "the app did not end within 60 s of SIGTERM"
}

database_runs() {
  "$pg_ctl" status -D "$data/database" > /dev/null 2>&1
}

# The system key store, unlocked as a desktop session has it: the login keyring, made with a password for this
# throwaway machine (with an empty one, gnome-keyring would ask on screen to make it).
printf 'smoke-test' | gnome-keyring-daemon --unlock --components=secrets > /dev/null

echo "First start: the app writes its settings, creates its own database and starts it"
start_app
wait_for app.start 1 180
line="$(cat "$data"/logs/app.*.log | grep '"event":"app.start"' | tail -n 1)"
[[ "$line" == *"\"database\":\"PostgreSQL $PG_VERSION on 127.0.0.1:"* ]] ||
  fail "the app does not say it runs on its own PostgreSQL $PG_VERSION on 127.0.0.1: $line"
grep -q '^own_server = true' "$data/settings.toml" || fail "settings.toml does not say own_server = true"
[ "$(count db.own_created)" -eq 1 ] || fail "the app log does not say the database was created once"
[ "$(count db.own_started)" -eq 1 ] || fail "the app log does not say the database was started once"
database_runs || fail "pg_ctl says the app's database does not run"

echo "Opened again while it runs: the second copy ends by itself, the running one goes on"
"$program" >> "$output" 2>&1 &
again=$!
for _ in $(seq 30); do
  kill -0 "$again" 2> /dev/null || break
  sleep 1
done
if kill -0 "$again" 2> /dev/null; then
  kill -KILL "$again"
  fail "a second copy of the app keeps running"
fi
wait "$again" || fail "the second copy ended with code $?"
wait_for app.opened_again 1 30
[ "$(count app.starting)" -eq 1 ] || fail "the second copy went on to its start-up"
[ "$(count db.own_stopped)" -eq 0 ] || fail "the second copy stopped the database of the running one"
database_runs || fail "pg_ctl says the app's database does not run after the app was opened again"

echo "SIGTERM: the app stops in order and stops its database"
stop_app
[ "$(count app.stop)" -eq 1 ] || fail "the app log does not say the app stopped in order"
[ "$(count db.own_stopped)" -eq 1 ] || fail "the app log does not say the database stopped"
database_runs && fail "the app's database still runs after the app stopped"

echo "Second start: the same database starts again"
start_app
wait_for app.start 2 120
[ "$(count db.own_created)" -eq 1 ] || fail "the second start created another database"
[ "$(count db.own_started)" -eq 2 ] || fail "the second start did not start the database"
database_runs || fail "pg_ctl says the app's database does not run after the second start"
stop_app
database_runs && fail "the app's database still runs after the app stopped again"

echo "Smoke test passed: $(sed -n 's/.*"database":"\([^"]*\)".*/\1/p' <<< "$line"), in $data/database"
