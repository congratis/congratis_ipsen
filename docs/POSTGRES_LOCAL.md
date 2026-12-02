# Local PostgreSQL development

PG1 adds PostgreSQL as a development/test dependency without changing the
application's production runtime. The application continues to use RethinkDB
until the separately reviewed PG4 cutover.

## Start a clean local PostgreSQL 18 instance

From the repository root:

```sh
docker compose -f deploy/docker-compose.postgres.yml up -d --wait
```

The development-only defaults are:

- Database: `congratis_dev`
- User: `congratis_dev`
- Password: `congratis_dev_only`
- Host port: `54329`

These defaults are intentionally limited to the local development Compose file.
Override them with `PG_DEV_DATABASE`, `PG_DEV_USER`, `PG_DEV_PASSWORD` and
`PG_DEV_PORT` when needed. Never reuse the development password in production.

## Apply migrations and verify readiness

Run the migration owner explicitly, then run the schema/constraint probe:

```sh
export DATABASE_URL='postgres://congratis_dev:congratis_dev_only@127.0.0.1:54329/congratis_dev?sslmode=disable'
cargo run --locked --bin postgres-migrate
cargo run --locked --bin postgres-probe
```

The probe verifies PostgreSQL 18+, all required tables, the latest embedded
SQLx migration, and representative relational constraints inside a rolled-back
transaction. A successful probe is the readiness check for this standalone
PostgreSQL foundation.

## Stop the local database

```sh
docker compose -f deploy/docker-compose.postgres.yml down
```

The named `postgres_dev_data` volume is retained. To discard this local
development database and recreate it from migrations, use
`docker compose -f deploy/docker-compose.postgres.yml down --volumes`.
This command affects only the volume declared by this development Compose file.

No production Compose service, secret, database volume, or running application
is changed by these instructions.
