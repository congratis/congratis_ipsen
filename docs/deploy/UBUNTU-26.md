# Production deployment — Ubuntu 26.04 LTS

This runbook deploys the fresh production release on Ubuntu 26.04 (Resolute) with `deploy/scripts/deploy-fresh-production.sh`. It assumes DNS and the public TLS certificate are already configured. The script deploys `main` and intentionally clears application records from `ornaments`, `auth_sessions`, and `campaigns`; it preserves the RethinkDB database, tables, indexes, named volume, and host avatar directory.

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

## 0. Important: understand the fresh reset

This is a **fresh application deployment**, not a data-preserving app upgrade. The script performs two explicit confirmations and deletes all records from `congratis.ornaments`, `congratis.auth_sessions`, and `congratis.campaigns`. Existing greetings, invitation tokens, campaign definitions, and sessions are therefore intentionally discarded. On startup the app recreates its protected default system campaign. The RethinkDB database, tables, indexes, and named volume remain; `/opt/congratis/data/avatars` is not cleared.

The script does not create backups and does not remove Docker volumes. Back up the database volume and avatar directory first (step 2). Remove retired containers and only the obsolete non-database volumes you have positively identified (step 5). Never remove the RethinkDB volume. Keep existing images; no global Docker prune is needed.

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

## 3. Prepare the release branch

The script itself runs `git fetch origin`, switches to `main`, and fast-forwards from `origin/main`. Therefore merge the approved `fix/new_frontend` PR into `main` only after all required checks are green. Do not run the script while the changes exist only on the feature branch.

Before running it, verify the checkout is clean and the remote is correct:

```bash
git status --short
git remote -v
git branch --show-current
```

The script refuses to continue if the working tree is dirty or `origin` is not exactly `git@github.com:congratis/congratis_ipsen.git`.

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

## 6. Run the fresh production deployment script

Run from `/opt/congratis`, with the same Compose project name and existing RethinkDB volume verified in step 1:

```bash
cd /opt/congratis
bash deploy/scripts/deploy-fresh-production.sh
```

The script validates `.env` and the existing GlobalSign certificate files, fetches and deploys `main`, validates Compose, starts the stack, waits for RethinkDB health, checks Nginx configuration, then invokes `scripts/reset-production-db.sh`. The reset helper asks for a second confirmation: type `CLEAR congratis` only after confirming that the application records listed in step 0 may be discarded.

The script's final checks call `https://congratis.online/api/health` and `https://www.congratis.online/api/health`. If any step fails, stop and inspect the logs; do not repeatedly rerun the reset without checking what already changed.

The script uses `docker compose up --remove-orphans`, which removes orphan containers from the active Compose project but does not remove named volumes or images. It does not perform a global container or volume cleanup.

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

**Data-retention rule:** the RethinkDB volume and `/opt/congratis/data/avatars` survive the fresh reset and must be retained. Application rows in `ornaments`, `auth_sessions`, and `campaigns` do not survive. Remove obsolete containers and explicitly identified non-database volumes only; never prune the RethinkDB volume.
