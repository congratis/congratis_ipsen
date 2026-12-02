#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DB_NAME="${1:-congratis}"
if [[ ! "$DB_NAME" =~ ^[A-Za-z0-9_-]+$ ]]; then
  echo "Invalid database name: $DB_NAME" >&2
  exit 1
fi

CONFIGURED_DB="$(grep '^POSTGRES_DB=' .env | tail -n 1 | cut -d= -f2- | tr -d '"')"
if [[ "$CONFIGURED_DB" != "$DB_NAME" ]]; then
  echo "Requested database does not match POSTGRES_DB in .env." >&2
  exit 1
fi

docker compose config --quiet
echo "This will permanently truncate all application tables in PostgreSQL database:"
echo "  $DB_NAME"
echo "SQLx migration history and PostgreSQL volume will be preserved."
read -r -p "Type CLEAR $DB_NAME to continue: " CONFIRM
if [[ "$CONFIRM" != "CLEAR $DB_NAME" ]]; then
  echo "Cancelled. No data was changed."
  exit 0
fi

echo "Stopping the app to prevent concurrent writes..."
docker compose stop app

restart_app() {
  docker compose start app >/dev/null
}
trap restart_app EXIT

docker compose exec -T postgres sh -c '
  exec psql --set=ON_ERROR_STOP=1 --username="$POSTGRES_USER" --dbname="$1" \
    --command="TRUNCATE TABLE event_outbox, greeting_likes, greetings, invitations, auth_sessions, campaigns RESTART IDENTITY CASCADE;"
' sh "$DB_NAME"

docker compose start app
trap - EXIT

echo
echo "PostgreSQL application data reset completed. Current containers:"
docker compose ps
