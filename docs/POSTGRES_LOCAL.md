# Local PostgreSQL development

The application runtime uses PostgreSQL 18 through SQLx and `PgStore`. The
main `docker-compose.yml` starts PostgreSQL, applies migrations through the
one-shot `migrate` service, then starts the app and Nginx. This guide describes
the smaller PostgreSQL-only development stack for migration and repository work.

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

The probe verifies PostgreSQL 18.x, required tables, migration state,
repository transactions, invitation/session behavior, likes, campaign deletion
and transactional outbox delivery.

## Stop the local database

```sh
docker compose -f deploy/docker-compose.postgres.yml down
```

The named `postgres_dev_data` volume is retained. To discard this local
development database and recreate it from migrations, use
`docker compose -f deploy/docker-compose.postgres.yml down --volumes`.
This command affects only the volume declared by this development Compose file.

These instructions affect only the local development database volume. They do
not deploy or change the production VPS.


## Connection configuration and ownership

The reusable PostgreSQL pool configuration is intentionally bounded:

| Variable | Default | Allowed range | Purpose |
|---|---:|---:|---|
| `DATABASE_MAX_CONNECTIONS` | `10` | 1–50 | Maximum connections in the application/probe pool |
| `DATABASE_ACQUIRE_TIMEOUT_SECS` | `10` | 1–120 | Maximum time to wait for a pooled connection |

`DATABASE_URL` is required and must be non-empty. Invalid integer values and
values outside the documented ranges fail configuration rather than silently
falling back. The pool verifies the server version, required tables and latest
SQLx migration before it is returned to a caller.

The migration command is deliberately separate from the reusable pool:
`postgres-migrate` opens a one-connection pool and applies the embedded,
versioned migrations. The `postgres-probe` binary is a mutating integration
probe: it creates uniquely named campaigns, sessions and outbox records while
checking constraints and repository behavior. Run it only against a disposable
database; it may leave test rows behind.

Recommended local sequence:

1. Start the isolated PostgreSQL Compose service.
2. Set `DATABASE_URL` for that local database.
3. Run `postgres-migrate` once to apply pending migrations.
4. Run `postgres-probe` to verify compatibility and constraints.
5. Only then use the database with code that calls `PgPoolConfig::connect_and_verify`.

Do not run the migration binary automatically from application startup or
from every application replica. Schema changes remain an explicit deployment
operation so application startup cannot race multiple migration runners.

The main Compose stack uses the `migrate` one-shot service before starting the
application. The standalone development Compose file remains useful for
repository work and probe runs. Production deployment is a separate operation
and is not performed by these local instructions.
