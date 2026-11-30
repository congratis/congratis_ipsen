# Production deployment — Ubuntu 26.04 LTS

This runbook updates the existing Congratis installation on Ubuntu 26.04 (Resolute), using the current Docker Compose stack. It assumes DNS and the public TLS certificate are already configured. It does **not** change DNS, request/renew certificates, reset application data, or remove Docker images.

Target:
- Hostname: `congratis.online`
- Checkout: `/opt/congratis`
- Compose file: `docker-compose.yml`
- App: `congratis:rethinkdb`, internal port `8080`
- RethinkDB: `rethinkdb:2.4.4-bookworm-slim`, internal port `28015`
- Nginx: `congratis-nginx:1.30.8`, public ports `80/443`
- TLS files: `/etc/congratis/tls/live/congratis.online/fullchain.pem` and `privkey.pem`
- Persistent avatar files: `/opt/congratis/data/avatars`
- Persistent database volume: Compose volume `rethinkdb_data` (actual Docker name is prefixed by the Compose project name)

## 0. Important: preserve production data

Do not run these commands during an in-place deployment:

- `docker compose down --volumes` / `docker compose down -v`
- `docker volume prune`
- `docker system prune --volumes`
- `docker rm -v` against the RethinkDB container
- `scripts/reset-production-db.sh`

The RethinkDB named volume contains the production database. The app's avatar directory is a host bind mount. Both must survive the deployment.

The existing script `deploy/scripts/deploy-fresh-production.sh` is intentionally destructive: it switches to `main` and clears application rows in the legacy tables. **Do not use it** for this data-preserving update.

Compose can remove/recreate containers and networks without deleting images or named volumes. We will keep the RethinkDB volume and avatar directory, remove the old project containers, and rebuild only the app and Nginx images. No global Docker prune is needed.

## 1. Verify the host and current containers

```bash
lsb_release -a
docker version
docker compose version
cd /opt/congratis

docker ps -a --format 'table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}'
docker volume ls
```

Identify the current app, Nginx and RethinkDB containers. Read the Compose project label and the RethinkDB mount before stopping anything:

```bash
docker inspect <old-app-container> --format '{{ index .Config.Labels "com.docker.compose.project" }}'
docker inspect <old-rethinkdb-container> --format '{{range .Mounts}}{{if eq .Destination "/data"}}type={{.Type}} name={{.Name}} source={{.Source}}{{end}}{{end}}'
```

Record the Compose project name and the exact RethinkDB volume name. The new deployment must use the **same Compose project name** so that Compose attaches the existing database volume rather than creating an empty one. If the old stack was launched with a non-default project name, export it for every Compose command below:

```bash
export COMPOSE_PROJECT_NAME=<recorded-project-name>
```

If the old RethinkDB `/data` mount is not a named volume, stop here and adapt the volume mapping to the actual mount. Do not continue with a guessed volume name.

## 2. Back up the database volume and avatars

Create a timestamped backup directory:

```bash
sudo install -d -m 0700 /opt/congratis/backups
sudo install -d -m 0750 /opt/congratis/data/avatars
```

Stop the existing Compose services so the database files are quiescent. Run this using the old stack's Compose project name and Compose file:

```bash
docker compose stop app nginx rethinkdb
```

Set `DB_VOLUME` to the exact volume name recorded in step 1, then archive it:

```bash
DB_VOLUME=<exact-existing-rethinkdb-volume-name>
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
docker run --rm \
  -v "${DB_VOLUME}:/data:ro" \
  -v /opt/congratis/backups:/backup \
  alpine:3.20 \
  sh -c "tar -czf /backup/rethinkdb-${STAMP}.tar.gz -C /data ."
sudo tar -czf "/opt/congratis/backups/avatars-${STAMP}.tar.gz" \
  -C /opt/congratis/data avatars
sudo chmod 0600 /opt/congratis/backups/*"${STAMP}"*.tar.gz
```

Confirm both archives exist and are non-empty before proceeding:

```bash
sudo ls -lh /opt/congratis/backups/*"${STAMP}"*.tar.gz
```

Also make a protected copy of the current `.env` and note the old app image ID:

```bash
sudo cp -a .env "/opt/congratis/backups/env-${STAMP}"
docker image inspect congratis:rethinkdb --format '{{.Id}}'
docker image tag congratis:rethinkdb "congratis:rollback:${STAMP}"
docker image tag congratis-nginx:1.30.8 "congratis-nginx:rollback:${STAMP}"
```

These rollback tags must be created **before** rebuilding either image. Keep the same `STAMP` value for the deployment session.

## 3. Update the checkout

The branch for this redesign is `fix/new_frontend`. Deploy it only after the corresponding PR checks are green and the release owner has approved deploying that branch.

```bash
git status --short
git fetch origin
git switch fix/new_frontend
git pull --ff-only origin fix/new_frontend
```

If the working tree is not clean, stop and preserve local changes before switching branches.

## 4. Configure production environment

Keep the existing `.env` when possible: in particular, preserve the current `RETHINKDB_PASSWORD` because the existing database already has an administrator password. Do not generate a new one for an existing data directory.

If the checkout has no `.env`, create it from the example and fill in all secrets:

```bash
cp .env.example .env
chmod 0600 .env
```

Required production values:

```dotenv
DOMAIN=congratis.online
TLS_MODE=globalsign
PUBLIC_BASE_URL=https://congratis.online
COOKIE_SECURE=true
RETHINKDB_DB=congratis
RETHINKDB_HOST=rethinkdb
RETHINKDB_PORT=28015
RETHINKDB_USER=admin
HOST=0.0.0.0
PORT=8080
RUST_LOG=info
ADMIN_USERNAME=admin
```

Set `RETHINKDB_PASSWORD` to the **existing** database password and `ADMIN_PASSWORD_HASH` to an Argon2id hash for the intended administrator password. Do not commit `.env` or paste secrets into a terminal transcript.

Check the certificate and key already installed on the host:

```bash
sudo test -s /etc/congratis/tls/live/congratis.online/fullchain.pem
sudo test -s /etc/congratis/tls/live/congratis.online/privkey.pem
sudo openssl x509 -in /etc/congratis/tls/live/congratis.online/fullchain.pem -noout -subject -issuer -dates
```

The Nginx container mounts `/etc/congratis/tls` read-only at `/etc/globalsign`. It expects the two files at `/etc/globalsign/live/congratis.online/`. No DNS or certificate issuance step is required for this runbook.

Build the app image, then generate the admin password hash without putting the password in shell history:

```bash
docker compose build app
read -rsp 'New admin password (minimum 14 bytes): ' ADMIN_PASSWORD
echo
ADMIN_PASSWORD_HASH=$(ADMIN_PASSWORD="$ADMIN_PASSWORD" docker compose run --rm --no-deps -e ADMIN_PASSWORD app hash-admin-password)
unset ADMIN_PASSWORD
sed -i "s|^ADMIN_PASSWORD_HASH=.*|ADMIN_PASSWORD_HASH=$ADMIN_PASSWORD_HASH|" .env
chmod 0600 .env
```

If `.env` already contains multiple `ADMIN_PASSWORD_HASH` lines, edit it so exactly one remains. Validate the final configuration without printing secrets:

```bash
docker compose config --quiet
```

## 5. Remove old containers, keep images and database volume

The previous containers must release ports 80/443 before the new Nginx container starts. With the same Compose project name established in step 1:

```bash
docker compose down --remove-orphans
```

This removes the old Compose containers and project networks. It does **not** remove named volumes or images. Do not add `--volumes` / `-v`.

If unrelated legacy containers remain, inspect them individually and remove only those that are confirmed to belong to the retired Congratis stack. Do not use `docker rm -f $(docker ps -aq)`. If you want to delete obsolete non-database volumes, first inspect each volume's mounts and remove only explicitly identified disposable volumes. Never remove the RethinkDB volume recorded in step 1.

Docker images such as `nginx`, `rust`, `rethinkdb`, and the existing Congratis images are not removed by `docker compose down`. Do not run `docker image prune` or `docker system prune`.

## 6. Start the new stack

Validate Compose, then start RethinkDB first. With the recorded project name, Compose should reuse the existing `rethinkdb_data` volume:

```bash
docker compose config --quiet
docker compose up -d rethinkdb

for attempt in $(seq 1 60); do
  DB_ID=$(docker compose ps -q rethinkdb)
  if [ -n "$DB_ID" ] && [ "$(docker inspect --format '{{.State.Health.Status}}' "$DB_ID" 2>/dev/null || true)" = healthy ]; then
    break
  fi
  if [ "$attempt" -eq 60 ]; then
    docker compose ps
    docker compose logs --tail=150 rethinkdb
    echo "RethinkDB did not become healthy; stop and investigate." >&2
    exit 1
  fi
  sleep 5
done

docker compose build app nginx
docker compose up -d app nginx
```

Do not run the `rethinkdb-reset` tool or any fresh-install/reset script. The app should connect to the existing database.

## 7. Verify production

```bash
docker compose ps
docker compose logs --tail=100 app nginx rethinkdb
docker compose exec -T nginx nginx -t
curl --fail --show-error --silent https://congratis.online/api/health
curl --fail --show-error --silent --head https://congratis.online/
```

Confirm:
- RethinkDB is `healthy`.
- App and Nginx containers are running.
- `https://congratis.online/api/health` returns HTTP 200.
- The site loads over HTTPS and the browser reports a valid certificate.
- Existing campaigns, greetings and avatars are still present.
- Login works and secure session cookies are issued.

The script `deploy/scripts/smoke-test-api.sh` is an integration test, not a read-only health check: it creates invitations and greetings and changes session state. Run it only against a disposable/staging database, not against production data.

## 8. Rollback

The old app and Nginx images were tagged in step 2 before the build. If the new app is unhealthy, restore the previous app image and recreate only the app container:

```bash
docker image tag "congratis:rollback:${STAMP}" congratis:rethinkdb
docker compose up -d --no-build --no-deps --force-recreate app
docker compose logs --tail=100 app
```

If Nginx configuration is the problem, restore its saved image tag with `docker image tag "congratis-nginx:rollback:${STAMP}" congratis-nginx:1.30.8`, then run `docker compose up -d --no-build --no-deps --force-recreate nginx`. Inspect `docker compose logs nginx` and the mounted certificate paths before changing anything. Keep the RethinkDB volume and backups untouched during rollback.

---

**Data-retention rule:** the database volume and `/opt/congratis/data/avatars` are production state. Remove old containers if necessary, but do not delete these data locations or prune Docker volumes as part of deployment.
