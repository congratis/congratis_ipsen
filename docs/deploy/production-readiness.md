# Production readiness checklist

This checklist is the release gate for `congratis.online`. A green CI run validates the
repository and a disposable stack; it does not authorize a destructive production reset.

## Automated release checks

Every push to `main` runs the complete component matrix:

- Frontend: Rust/WASM compile, frontend unit tests, Clippy, rustfmt, Rollup build and Playwright E2E.
- Backend: all targets compile, Clippy with warnings denied, all Rust tests against an isolated RethinkDB service, rustfmt and the RethinkDB driver probe.
- Security: `cargo audit` for both backend and WASM lockfiles.
- Infrastructure: shell syntax, Compose configuration, Nginx bootstrap and TLS configuration.
- Production stack: production image build, Compose validation, Nginx reverse-proxy smoke test, cache/fingerprinted asset checks and real API/SSE/admin/WebSocket integration smoke tests.

The production workflow uses disposable credentials and a disposable database volume. Its cleanup
must never be copied to the production host.

## Production host preflight

Before running `deploy/scripts/deploy-fresh-production.sh` on the VPS:

1. Confirm the checkout is `main`, the working tree is clean, and the deployed commit is the exact
   commit whose complete CI matrix passed.
2. Confirm `.env` contains production-only values:
   - `DOMAIN=congratis.online`
   - `TLS_MODE=globalsign`
   - `PUBLIC_BASE_URL=https://congratis.online`
   - `COOKIE_SECURE=true`
   - `RETHINKDB_DB=congratis`
   - unique, strong `RETHINKDB_PASSWORD` and a real Argon2id `ADMIN_PASSWORD_HASH`.
3. Verify the GlobalSign certificate and private key exist under
   `/etc/congratis/tls/live/congratis.online/`, the certificate covers both the apex and
   `www` hostname, and the chain is trusted.
4. Verify DNS for both `congratis.online` and `www.congratis.online`; check that no stale AAAA
   record directs clients to an unreachable IPv6 endpoint.
5. Check ports 80/443, Docker daemon health, free disk space, and that no unrelated service owns
   those ports.
6. Preserve `/opt/congratis/data/avatars`. Do not remove the named RethinkDB volume and do not run
   `docker compose down -v` or `docker system prune --volumes`.
7. Take and verify an independent RethinkDB backup/snapshot before any fresh reset. Store it outside
   the Docker volume and outside the application checkout. The current fresh-deploy script does
   **not** create a backup automatically.
8. Review the reset confirmation carefully: the script irreversibly clears every row in
   `congratis.ornaments`, `congratis.auth_sessions` and `congratis.campaigns`. Proceed only when
   this data loss is explicitly intended and the backup has been verified.

## Deployment verification

After deployment, verify all of the following from outside the VPS:

- `https://congratis.online/api/health` and `https://www.congratis.online/api/health` return success.
- Both hostnames present the expected valid certificate and redirect/canonical behavior.
- The landing page loads the fingerprinted JS bundle and its cache headers are immutable.
- Participant invitation exchange, session/CSRF enforcement, greeting submission and duplicate
  protection work.
- Admin login and management endpoints work; SSE and authenticated WebSocket connections upgrade.
- RethinkDB and Nginx remain healthy after a restart; inspect application logs for migration errors.

## Known deployment hazard

A previous production-start attempt failed migration verification because an invitation referenced
a missing campaign. Do not treat a successful image build or healthy RethinkDB container as proof
that the application migration is safe. Inspect the application logs and database consistency
before resetting or retrying. Keep the verified backup until the complete post-deploy smoke test
has passed.
