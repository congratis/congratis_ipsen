# Fresh PostgreSQL deployment — Ubuntu 26.04 LTS

This runbook describes the PostgreSQL 18 target deployment on the existing Ubuntu 26.04 VPS. It is **not** a data-preserving RethinkDB migration. PG4 does not read or convert old RethinkDB records. The old RethinkDB volume is left untouched by the new Compose configuration and must not be removed until the new deployment is verified and its disposal is separately approved.

> Do not execute this runbook until the PG4 changes are merged to `main` and production cutover is explicitly authorized.

## Target

- Hostname: `congratis.online`
- Checkout: `/opt/congratis`
- App image: `congratis:postgresql`, internal port 8080
- Database: `postgres:18`, internal port 5432, private Docker network only
- Migration service: one-shot Compose service `migrate`
- Nginx: `congratis-nginx:1.30.8`, public ports 80/443
- TLS files: `/etc/congratis/tls/live/congratis.online/fullchain.pem` and `privkey.pem`
- Avatars: `/opt/congratis/data/avatars`
- New database volume: Compose volume `postgres_data`

## 1. Verify the host and back up retained files

```bash
lsb_release -a
docker version
docker compose version
free -h
swapon --show
df -h /
cd /opt/congratis
docker ps -a --format 'table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}'
docker volume ls
STAMP=$(date -u +%Y%m%dT%H%M%SZ)
sudo install -d -m 0700 /opt/congratis/backups
sudo tar -czf "/opt/congratis/backups/avatars-$STAMP.tar.gz" -C /opt/congratis/data avatars
sudo cp -a .env "/opt/congratis/backups/env-$STAMP"
sudo chmod 0600 /opt/congratis/backups/*"$STAMP"*
```

On a small VPS, configure 2 GiB swap before building release images. Do not overwrite an existing swapfile. Keep the old RethinkDB volume as a separate rollback/archive artifact; it is not imported into PostgreSQL.

## 2. Configure PostgreSQL and TLS

Create or edit `/opt/congratis/.env` with mode 0600:

```dotenv
DOMAIN=congratis.online
TLS_MODE=globalsign
PUBLIC_BASE_URL=https://congratis.online
COOKIE_SECURE=true
POSTGRES_DB=congratis
POSTGRES_USER=congratis
POSTGRES_PASSWORD=<long-random-secret>
AVATAR_HOST_DIR=/opt/congratis/data/avatars
DATABASE_URL=postgres://congratis:<url-encoded-password>@postgres:5432/congratis
DATABASE_MAX_CONNECTIONS=10
DATABASE_ACQUIRE_TIMEOUT_SECS=10
HOST=0.0.0.0
PORT=8080
RUST_LOG=info
ADMIN_USERNAME=admin
ADMIN_PASSWORD_HASH=<argon2id-hash>
INVITATION_LINK_SECRET=<openssl rand -hex 32>
```

The password in `DATABASE_URL` must be URL-encoded and match `POSTGRES_PASSWORD`. Verify the GlobalSign files:

```bash
sudo test -s /etc/congratis/tls/live/congratis.online/fullchain.pem
sudo test -s /etc/congratis/tls/live/congratis.online/privkey.pem
sudo openssl x509 -in /etc/congratis/tls/live/congratis.online/fullchain.pem -noout -subject -issuer -dates
```

## 3. Validate and deploy

Confirm the checkout is clean and the origin is the expected private repository:

```bash
git status --short
git remote get-url origin
git branch --show-current
```

Run only after PG4 is merged and production cutover approved:

```bash
bash deploy/scripts/deploy-fresh-production.sh
```

Type exactly `DEPLOY PG4 congratis.online` when prompted. The script fetches and fast-forwards `main`, validates Compose, starts PostgreSQL, runs SQLx migrations, then starts the app and Nginx.

The script invokes the database reset helper, which asks for a second confirmation: `CLEAR congratis`. This truncates application tables in PostgreSQL. Do not confirm unless a fresh empty application database is intended.

The Compose stack does not publish PostgreSQL or the Rust app to the host. Only Nginx binds ports 80/443.

## 4. Verify

```bash
docker compose ps
docker compose logs --tail=100 postgres migrate app nginx
docker compose exec -T nginx nginx -t
curl --fail --show-error --silent https://congratis.online/api/health
curl --fail --show-error --silent https://www.congratis.online/api/health
```

For a disposable staging database only, the API smoke test exercises participant exchange, greeting submission and outbox-to-SSE delivery. Do not run it against production; it creates records and changes sessions.

## 5. Rollback and retained volumes

The new PostgreSQL volume `postgres_data` is independent of the old RethinkDB volume. The new app cannot read a RethinkDB volume. Keep the old volume and previous image tags until PostgreSQL is verified.

Do not run `docker compose down --volumes`, `docker volume prune`, `docker image prune` or `docker system prune`. Removing the old RethinkDB volume is a separate destructive action requiring explicit approval.

Rollback to the old RethinkDB release requires restoring the previous Compose file, image and RethinkDB environment variables. PostgreSQL data is not automatically copied back to RethinkDB.
