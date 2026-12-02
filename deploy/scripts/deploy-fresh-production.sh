#!/usr/bin/env bash
set -Eeuo pipefail

# Fresh PostgreSQL-backed production deployment.
# No RethinkDB data is migrated or mounted; its old volume is not deleted.

ROOT="/opt/congratis"
DOMAIN="congratis.online"
DATABASE="congratis"

cd "$ROOT"

if [[ ! -d .git || ! -f docker-compose.yml || ! -f .env ]]; then
  echo "Expected Git checkout, docker-compose.yml and existing .env under $ROOT." >&2
  exit 1
fi

if [[ -n "$(git status --porcelain)" ]]; then
  echo "Working tree is not clean. Commit or safely preserve local changes before deploying." >&2
  git status --short
  exit 1
fi

if [[ "$(git remote get-url origin)" != "git@github.com:congratis/congratis_ipsen.git" ]]; then
  echo "Unexpected origin remote. Refusing to deploy from this checkout." >&2
  exit 1
fi

if ! grep -Eq '^DOMAIN=["']?congratis[.]online["']?$' .env \
  || ! grep -Eq '^TLS_MODE=["']?globalsign["']?$' .env \
  || ! grep -Eq '^PUBLIC_BASE_URL=["']?https://congratis[.]online["']?$' .env \
  || ! grep -Eq '^COOKIE_SECURE=["']?true["']?$' .env \
  || ! grep -Eq '^POSTGRES_DB=["']?congratis["']?$' .env \
  || ! grep -Eq '^POSTGRES_USER=.+$' .env \
  || ! grep -Eq '^POSTGRES_PASSWORD=.+$' .env \
  || ! grep -Eq '^DATABASE_URL=postgres://.+@postgres:5432/congratis([?].*)?$' .env; then
  echo ".env must target congratis.online, GlobalSign TLS, secure cookies and PostgreSQL database congratis." >&2
  exit 1
fi

sudo test -s "/etc/congratis/tls/live/$DOMAIN/fullchain.pem"
sudo test -s "/etc/congratis/tls/live/$DOMAIN/privkey.pem"

echo "This deploys the PostgreSQL-backed main branch."
echo "Old RethinkDB records are not migrated. The old RethinkDB volume is not deleted."
echo "The reset helper will separately ask before truncating PostgreSQL application tables."
echo "No database backup will be made by this script."
echo
read -r -p "Type DEPLOY PG4 $DOMAIN to continue: " CONFIRM
if [[ "$CONFIRM" != "DEPLOY PG4 $DOMAIN" ]]; then
  echo "Cancelled. No deployment or database changes were made."
  exit 0
fi

git fetch origin
git switch main
git pull --ff-only origin main

docker compose config --quiet
docker compose up -d --build --pull never --remove-orphans

echo "Waiting for PostgreSQL health..."
for attempt in $(seq 1 60); do
  db_id="$(docker compose ps -q postgres)"
  if [[ -n "$db_id" ]] && [[ "$(docker inspect --format '{{.State.Health.Status}}' "$db_id" 2>/dev/null || true)" == "healthy" ]]; then
    break
  fi
  if [[ "$attempt" -eq 60 ]]; then
    echo "PostgreSQL did not become healthy." >&2
    docker compose ps
    docker compose logs --tail=100 postgres
    exit 1
  fi
  sleep 5
done

echo "Waiting for the SQLx migration service..."
for attempt in $(seq 1 60); do
  migrate_id="$(docker compose ps -q migrate)"
  if [[ -n "$migrate_id" ]]; then
    state="$(docker inspect --format '{{.State.Status}}' "$migrate_id" 2>/dev/null || true)"
    exit_code="$(docker inspect --format '{{.State.ExitCode}}' "$migrate_id" 2>/dev/null || true)"
    if [[ "$state" == "exited" && "$exit_code" == "0" ]]; then
      break
    fi
    if [[ "$state" == "exited" && "$exit_code" != "0" ]]; then
      echo "PostgreSQL migration service failed with exit code $exit_code." >&2
      docker compose logs --tail=150 migrate postgres
      exit 1
    fi
  fi
  if [[ "$attempt" -eq 60 ]]; then
    echo "SQLx migrations did not complete." >&2
    docker compose ps
    docker compose logs --tail=150 migrate postgres
    exit 1
  fi
  sleep 5
done

docker compose exec -T nginx nginx -t

echo "Clearing application rows from the new PostgreSQL database."
bash scripts/reset-production-db.sh "$DATABASE"

echo "Waiting for the application and HTTPS reverse proxy..."
for attempt in $(seq 1 30); do
  if curl -fsS --max-time 5 "https://$DOMAIN/api/health" >/dev/null; then
    break
  fi
  if [[ "$attempt" -eq 30 ]]; then
    echo "Application health check failed after reset." >&2
    docker compose ps
    docker compose logs --tail=150 postgres migrate app nginx
    exit 1
  fi
  sleep 5
done

curl -fsS --max-time 10 "https://www.$DOMAIN/api/health" >/dev/null
docker compose ps
echo
echo "Fresh PostgreSQL deployment completed. HTTPS health checks passed."
