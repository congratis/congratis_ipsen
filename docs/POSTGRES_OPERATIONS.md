# PostgreSQL operations: backup, restore and recovery

This procedure applies to the PostgreSQL 18 deployment in the root
`docker-compose.yml`. It is an operator runbook, not an automated production
operation. Commands below are examples; execute them only after checking the
target Compose project and database.

## What must be backed up

Congratis stores relational state in PostgreSQL and participant avatar files
outside the database. A recoverable backup therefore includes:

- a PostgreSQL logical dump;
- the avatar data directory/volume;
- the deployment configuration needed to recreate the compatible application
  (without copying secrets into the backup repository).

Take the database dump and avatar snapshot in the same maintenance window.
For strict point-in-time consistency while uploads are active, briefly pause
writes or use a coordinated filesystem/volume snapshot. A database dump alone
does not restore avatar files.

Store backups off-host, encrypt them at rest and in transit, restrict access,
and apply a documented retention policy. Do not store production dumps in Git.

## Create a logical backup

Run from the repository root on the host that owns the intended Compose
project. Confirm that `.env` points to the intended database first.

```sh
set -euo pipefail
umask 077
mkdir -p backups
backup="backups/congratis-$(date -u +%Y%m%dT%H%M%SZ).dump"

docker compose exec -T postgres sh -c \
  'exec pg_dump --format=custom --no-owner --no-acl --username="$POSTGRES_USER" "$POSTGRES_DB"' \
  > "$backup"

test -s "$backup"
docker compose exec -T postgres pg_restore --list - < "$backup" >/dev/null
sha256sum "$backup" > "$backup.sha256"
printf 'Created %s\n' "$backup"
```

Copy the dump, checksum and matching avatar snapshot to protected off-host
storage. A successful `pg_dump` exit status and `pg_restore --list` confirm
that the archive is readable; they do not prove that a restore will succeed.

## Restore into a separate database

Never test restoration over the live database. First create an isolated target
database on the intended PostgreSQL instance. The example name below must not
already exist.

```sh
set -euo pipefail
set -a
. ./.env
set +a
restore_db="congratis_restore_check"
backup="backups/congratis-YYYYMMDDTHHMMSSZ.dump"

sha256sum --check "$backup.sha256"
docker compose exec -T postgres createdb -U "$POSTGRES_USER" "$restore_db"
docker compose exec -T postgres pg_restore \
  --exit-on-error --no-owner --no-acl \
  --username "$POSTGRES_USER" --dbname "$restore_db" \
  < "$backup"
```

Inspect the restored schema and representative data before considering the
exercise successful:

```sh
docker compose exec -T postgres psql -v ON_ERROR_STOP=1 \
  -U "$POSTGRES_USER" -d "$restore_db" \
  -c 'SELECT version FROM _sqlx_migrations ORDER BY version;' \
  -c 'SELECT count(*) AS campaigns FROM campaigns;' \
  -c 'SELECT count(*) AS invitations FROM invitations;' \
  -c 'SELECT count(*) AS greetings FROM greetings;'
```

Also restore the matching avatar snapshot into an isolated avatar directory
and verify that referenced files exist. Remove the temporary database and
restored files after the exercise:

```sh
docker compose exec -T postgres dropdb -U "$POSTGRES_USER" "$restore_db"
```

A restore drill should be performed periodically and after material schema or
deployment changes. Record the backup timestamp, tested restore duration,
application version and result. Define operational RPO/RTO targets separately;
this repository does not assume a backup frequency or promise a recovery time.

## Migrations and rollback limits

- Migrations are versioned SQLx migrations in `migrations/` and are applied by
  the one-shot `migrate` service before the application starts.
- Run migrations as an explicit deployment step. Do not start migration
  runners independently from multiple app replicas.
- Treat applied migrations as forward-only. The repository does not provide a
  general reversible migration for every schema change; do not assume that
  downgrading the application binary also downgrades the database.
- Before a release, take and verify a backup and confirm that the target
  application version is compatible with the migrated schema.
- If a migration or release must be rolled back and no safe forward fix exists,
  restore the pre-change backup into a new database, restore the matching avatar
  snapshot, then point the compatible previous application version at that
  restored database. Plan the cutover explicitly; do not overwrite the current
  database in place.
- Never delete the current database/volume until the restored instance has
  passed verification and the recovery decision is approved.

## Recovery checklist

1. Identify the last known-good database dump and matching avatar snapshot.
2. Verify checksums and preserve the original backup unchanged.
3. Restore into a new database and isolated avatar location.
4. Verify SQLx migration versions, core row counts, application connectivity
   and avatar references.
5. Confirm the application version/schema compatibility before switching
   traffic.
6. Record data-loss window, restore duration and any unrecovered files.
7. Keep the former database and backup protected until recovery is accepted.

These steps do not authorize or perform a production deployment, database
reset, volume deletion or live restore.
