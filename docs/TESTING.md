# Testing strategy

## Goal

Tests must prove application invariants and storage behavior, not merely successful compilation. The required CI workflow is intentionally focused on **Rust + PostgreSQL 18 only**, as agreed for the PG migration work.

## Automated CI merge gate

The required workflow runs only:

1. `cargo check --workspace --all-targets --locked`;
2. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`;
3. `cargo test --workspace --locked`;
4. `cargo fmt --all -- --check`;
5. PostgreSQL 18 service startup, SQLx migrations, connection/schema verification and the PostgreSQL repository/outbox probe.

Frontend/Playwright, Docker/Nginx full-stack checks, RethinkDB checks and Cargo Audit are deliberately not part of this focused CI workflow. Do not add them back without explicit agreement. The existing frontend/E2E suite remains available for separately requested frontend regression work.

## Rust and PostgreSQL coverage

### Domain/unit

- campaign size 1–35;
- exact-name deletion confirmation and protection of `legacy-default`;
- secret hashing and validation;
- invitation/session state transitions;
- one greeting per participant;
- presence 30-second activity expiry boundary and disconnected participant handling.

### PostgreSQL 18 integration probe

The `postgres-probe` binary is a **mutating integration probe**, not a read-only health check. Run it only against a disposable development/CI database. It creates uniquely named campaigns, sessions and outbox events.

Coverage includes:

- fresh migrations, required tables and schema version;
- campaign-scoped reads and participant projections;
- invitation batch extension and one-time exchange;
- atomic participant session creation, expiry/revocation and pruning;
- duplicate greeting rejection;
- writing/voting phase gates and concurrent like budget under row locking;
- revoke-vs-exchange race with exactly one winner;
- token reissue and rejection of the old token;
- retryable campaign deletion and avatar filename snapshot;
- transactional outbox rollback/no-notify, committed notification, event payload/SSE envelope, dispatch marking, missed-NOTIFY polling recovery and stable-ID replay after a simulated crash window.

The probe can leave test rows in its database. Use a fresh disposable database or reset the development volume before repeating it; never point it at production.

## HTTP/API and frontend regression

The repository retains Playwright coverage for participant/admin flows, campaign isolation, SSE reconnect/snapshot reconciliation, keyboard/focus behavior and presentation controls. These tests are not part of the focused PG CI workflow. Run them separately when explicitly requested or when frontend work requires them.

The API smoke script creates invitations and greetings and changes sessions. Run it only against a disposable/staging PostgreSQL database, never against production.

## Environment safety

- CI uses an ephemeral PostgreSQL 18 service container.
- Local integration work uses the isolated `deploy/docker-compose.postgres.yml` development volume.
- Never use production credentials or mutate production database/volumes from tests.
- No deploy, `docker compose down --volumes`, global Docker prune or production reset is part of CI.
- Live production cutover remains a separately authorized operational task.
