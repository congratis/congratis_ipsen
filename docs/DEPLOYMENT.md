# Production deployment — Congratis

> PG4 code and deployment configuration target PostgreSQL 18. The existing production VPS is not changed by repository work. Do not run the deployment script until PG4 is merged and the production cutover is explicitly approved.

- Repository: `congratis/congratis_ipsen`, production branch `main`.
- Host: Ubuntu 26.04 LTS, domain `congratis.online`.
- Stack: Rust/Axum + PostgreSQL 18 + Nginx in Docker Compose.
- TLS: manually managed GlobalSign certificate.

Only Nginx publishes host ports 80/443. The Rust app and PostgreSQL stay on private Docker networks. PostgreSQL is not published to the host or internet.

## Storage and data-retention boundary

PostgreSQL is the sole storage backend in the PG4 application. Migrations run in the one-shot Compose service `migrate` before the app starts. Realtime delivery uses the transactional outbox, PostgreSQL LISTEN/NOTIFY and ordered polling; there is no RethinkDB changefeed or dual-write.

Old RethinkDB production data is **not migrated** by PG4. The deployment creates/uses the separate `postgres_data` volume. The old RethinkDB volume is not mounted by the new Compose file and is not removed by `docker compose up --remove-orphans`; retain it until the new deployment is verified and its disposal is separately approved.

## Configure the VPS

Prerequisites: Ubuntu 26.04, Docker Engine and Compose plugin, DNS for apex and www, inbound TCP 80/443, persistent disk space, and GlobalSign certificate files:

- `/etc/congratis/tls/live/congratis.online/fullchain.pem`
- `/etc/congratis/tls/live/congratis.online/privkey.pem`

Create `/opt/congratis/.env` with mode 0600. Required values:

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
ADMIN_USERNAME=admin
ADMIN_PASSWORD_HASH=<argon2id-hash>
INVITATION_LINK_SECRET=<openssl rand -hex 32>
```

Use the same password in `POSTGRES_PASSWORD` and `DATABASE_URL`; URL-encode reserved characters in the URL. Never commit `.env`.

## Deploy after explicit approval

The script validates the checkout, origin, production environment and TLS files, fast-forwards `main`, validates Compose, builds the app image, starts PostgreSQL and SQLx migrations, then waits for HTTPS health.

```bash
cd /opt/congratis
bash deploy/scripts/deploy-fresh-production.sh
```

It requires the exact confirmation `DEPLOY PG4 congratis.online`. It then invokes `scripts/reset-production-db.sh`, which separately requires `CLEAR congratis` before truncating PostgreSQL application tables. This is a fresh empty application deployment, not a data-preserving migration.

Do not run these scripts during code review or CI. Production deployment, database reset and removal of the old RethinkDB volume require separate explicit approval.

## Verify

```bash
docker compose ps
docker compose logs --tail=100 postgres migrate app nginx
docker compose exec -T nginx nginx -t
curl --fail --show-error --silent https://congratis.online/api/health
curl --fail --show-error --silent https://www.congratis.online/api/health
```

Expected: PostgreSQL healthy, migration service exited successfully, app and Nginx running, both HTTPS health checks return HTTP 200. PostgreSQL and the app remain private.

The API smoke script creates invitations and greetings and changes session state. Run it only against a disposable/staging database, never against production data.

## Backups and rollback

Back up PostgreSQL with `pg_dump` and back up `/opt/congratis/data/avatars` before any destructive reset. The old RethinkDB volume is not a PostgreSQL backup and cannot be mounted as PostgreSQL data. Keep the old volume and previous app image until the new PostgreSQL deployment is verified; rollback to the old RethinkDB release requires restoring its old Compose/configuration and credentials as a separate operation.
