# Congratis — Development Roadmap

**Current implementation branch:** `main`  
**Frontend stack:** Rust, Dominator, WebAssembly, Rollup  
**Backend stack (target):** Rust, Axum, PostgreSQL 18.x, SQLx, Docker Compose, Nginx  
**Application storage:** PostgreSQL 18 via SQLx. The existing production VPS remains unchanged until a separately approved deployment.  
**Deployment target:** Ubuntu 26.04 LTS (Resolute)  
**Production domain:** `congratis.online`

This roadmap records product scope and verified implementation status. Green CI proves automated repository checks; it does not by itself prove that the live VPS deployment is complete.

## Product scope

Congratis is an interactive New Year greeting experience. An organizer creates a campaign, invites participants through individual one-time links, and participants submit one greeting each. The campaign page presents participants as ornaments on a Christmas tree. Visitors can watch submitted greetings as a festive presentation.

## Verified implementation status

| Area | Status | Evidence / remaining work |
|---|---|---|
| Rust/Dominator frontend and Rollup build | Implemented | WASM compile, Rollup build and Playwright in CI |
| Campaign size 1–35 | Implemented | Backend validation, campaign API, dynamic frontend and E2E sizes 1, 2, 20, 35 |
| Dynamic tree and ornament states | Implemented | API-backed states, responsive layout and E2E checks |
| Invitation and greeting submission | Implemented | One-time exchange, backend duplicate protection, validation and network error display |
| Draft recovery | Implemented | Browser localStorage, scoped by participant, cleared only after successful submission |
| Greeting viewer | Implemented | Dialog semantics, long-message layout and deterministic navigation |
| Candy-cane progress and SSE | Implemented | API snapshot, reconnect reconciliation and live updates |
| Presentation and Jingle Bells | Implemented | Controls, silent fallback, reduced-motion handling and attribution |
| Administration UI | Implemented | Login, named campaign creation, campaign list, participant management, invitation add/reissue/revoke and exact-name deletion |
| Multi-campaign isolation | Implemented | Campaign-scoped invitations, greetings, participant sessions and SSE; PostgreSQL probe verifies isolation and retryable deletion |
| Dialog keyboard accessibility | Implemented | Native modal focus trap, initial focus, Escape/close, focus restoration and draft preservation covered by Playwright |
| Focused Rust + PostgreSQL CI | Passed on PG4 branch | Rust check, Clippy, workspace tests, rustfmt, PostgreSQL 18 migrations and repository/outbox probe; Docker/production smoke remains pending |
| Live VPS deployment | Not yet verified | Deliberately not executed during repository development; requires separate authorization for production operations |

## 1. Frontend audit and stabilization

- Audit Dominator, Rust/WASM lifecycle, state management, API client, routing, styles and Rollup build.
- Verify loading, empty, success and error states.
- Review session handling, invitation exchange, CSRF protection and duplicate submission.
- Verify SSE lifecycle, reconnection, stale-data handling and cleanup.
- Preserve Rust + Dominator + WASM + Rollup. Do not introduce Trunk.

**Acceptance:** existing functionality is documented, automated tests pass, and changes do not destabilize the build.

## 2. Configurable campaign size: 1–35 participants

- Organizer selects the participant count when creating a campaign.
- Backend and frontend validate 1–35 inclusive.
- Generate exactly the configured number of invitations and ornament slots.
- Never silently discard participant data; campaign creation refuses to overwrite a non-empty campaign.

**Acceptance:** campaigns with 1, 2, 20 and 35 participants work end-to-end; invalid counts are rejected.

## 3. Christmas tree and participant interaction

- Illustrated tree with one interactive ornament per participant slot.
- Distinguish available, invited/in-progress and submitted states.
- Support desktop/mobile layouts and reduced-motion preferences.

**Acceptance:** every configured participant is represented exactly once and ornament state matches persisted backend state.

## 4. Invitation and greeting submission flow

- Exchange invitation links for participant sessions.
- Compose and submit one greeting; enforce uniqueness on the backend.
- Preserve drafts across reloads and recoverable network failures.
- Show expired/invalid invitation, session, validation and network errors.
- Update tree and progress through API/SSE.

**Acceptance:** invitation-to-submission flow and duplicate/expired cases are covered by browser tests.

## 5. Greeting viewer

- Dedicated greeting dialog with participant identity and full message.
- Long messages and narrow mobile screens remain readable.
- Deterministic previous/next navigation and semantic dialog labels.

**Acceptance:** greetings remain readable and navigable on desktop and mobile.

## 6. Candy-cane progress bar

- Festive red-and-white progress indicator.
- Calculate from submitted greetings / configured participant count.
- Update through SSE and reconcile from API after reconnect.
- Handle empty, complete and all supported campaign sizes.

**Acceptance:** progress matches persisted backend state without a page reload.

## 7. New Year presentation mode and Jingle Bells

- Dedicated presentation launched by Play, with user-initiated licensed/public-domain recording.
- Sequential greeting display and ornament highlighting.
- Play/pause, previous/next, mute, volume, replay and exit controls.
- Graceful silent fallback, reduced-motion support and source/license attribution.

**Acceptance:** audio failure never blocks viewing greetings; presentation handles empty, one and many greetings.

## 8. Administration UI

- Admin authentication and session handling.
- Create named campaigns and one-time invitations.
- View campaigns and campaign-scoped participant/invitation statuses.
- Add invitations to an existing campaign.
- Reissue or revoke eligible invitations; confirm destructive actions.
- Permanently delete a campaign only after exact-name confirmation; never delete legacy-default.
- Copy one-time links and receive live updates.

**Acceptance:** administration requires no direct database access; admin actions are authorized, CSRF-protected and tested.

## 9. Visual polish, accessibility and performance

- Responsive layout and consistent visual system.
- Keyboard-operable controls, visible focus and semantic labels.
- Escape dismissal, focus trap and focus restoration for modal dialogs.
- Sufficient contrast, reduced-motion support and explicit audio controls.
- Optimize images/audio and WASM loading.

**Acceptance:** core flows are usable on mobile and desktop, including keyboard-only interaction.

## 10. Quality assurance and production readiness

- Unit/integration tests for campaign size, participant allocation, progress and presentation sequencing.
- Playwright coverage for invitations, submission, duplicate prevention, admin workflows, SSE reconnect and presentation controls.
- Test empty, partial and complete campaigns, network interruption, expired sessions and audio denial.
- Verify Rollup build, Docker image, Nginx routing/static caching and full production Compose smoke test.
- Keep required CI green before merging/deploying.
- Deploy to the Ubuntu 26.04 LTS VPS, verify HTTPS and live API flows, and confirm persistent data and backups.

**Acceptance:** CI and production smoke tests pass, and the documented deployment procedure works on the live VPS.

## PostgreSQL migration — approved target architecture

**Decision:** replace RethinkDB with PostgreSQL as the application's sole persistent database. PostgreSQL 18.x is the selected target; use SQLx with checked migrations and compile-time/offline query validation where practical. The migration is a prerequisite to implementing the campaign phase workflow.

There are no legacy campaigns or user data that need to be preserved. This is therefore a clean storage-engine replacement, not a live data migration. Do not introduce a dual-write period or keep RethinkDB as a fallback after cutover: both create consistency and operational complexity without a legacy-data requirement.

### Migration stages

- [x] **PG0 — inventory and design (documentation-only).** Completed in [ADR 0004](docs/adr/0004-postgresql-storage.md), [architecture](docs/ARCHITECTURE.md), [module map](docs/MODULES.md) and [testing strategy](docs/TESTING.md).
  - Inventory all four RethinkDB collections, their keys/indexes, startup initialization, Store operations and legacy assignment.
  - Map current entities to campaigns, invitations, greetings, auth_sessions, greeting_likes and event_outbox.
  - Define composite campaign-scoped keys, unique token hashes, foreign keys, checks, indexes and SQL transaction boundaries.
  - Keep avatar files outside PostgreSQL; keep presence in process memory for the single-app-replica deployment; use transactional outbox + LISTEN/NOTIFY wake-up for SSE fan-out.
  - Select PostgreSQL 18.x and document migration ownership. Update ADR 0001 to use row locks and one transaction for phase advance. No application behavior or production infrastructure changes.

- [x] **PG1 — PostgreSQL foundation.**
  - Add SQLx and PostgreSQL connection/configuration handling.
  - Add versioned SQL migrations and a reproducible local/test database setup.
  - Add readiness/health checks that verify the database connection and schema version.
  - Keep secrets in environment configuration; provide safe example values only.
  - Add CI service-container coverage and fresh-database migration validation.
  - Do not yet switch production or remove the existing RethinkDB runtime.

- [x] **PG2 — PostgreSQL repository implementation.**
  - Relational schema and database invariants were established in PG1: campaigns, invitations/participant slots, greetings, auth_sessions, greeting_likes and event_outbox; a separate participants table is not required.
  - Implemented the PostgreSQL repository surface in `PgStore`: campaign create/list/get and summary projections; invitation create/add/list/reissue/revoke/exchange; greeting submit/list; participant and like projections; voting likes; administrator and participant session persistence/revocation/pruning; and retryable campaign deletion with a persisted avatar-file snapshot.
  - Completed the Store-contract comparison. PostgreSQL intentionally combines RethinkDB's separate `activate_invitation` + `create_auth_session` into atomic `exchange_invitation`; `claim_greeting` maps to `submit_greeting`; legacy invitation bootstrap maps to atomic campaign-plus-invitations creation; ornament reads map to typed invitation/participant/greeting projections; and multi-step campaign cleanup maps to `prepare_campaign_deletion` + `finalize_campaign_deletion`. These are semantic replacements, not missing operations.
  - Multi-row operations use transactions. Campaign rows are locked before invitation rows; voter invitation rows serialize each participant's like budget. Greeting submission and invitation exchange commit all related rows atomically. Conditional updates and constraints protect one-time invitations, one greeting per participant, unique likes and session scope.
  - PostgreSQL 18 probe covers campaign/read projections, invitation single-use and batch extension, duplicate greeting rejection, session lifecycle/pruning, voting-phase enforcement, concurrent revoke-vs-exchange (exactly one winner), token reissue, parallel likes from one voter (exactly five accepted), retryable deletion/avatar snapshot, and phase-update serialization behind an in-flight campaign `FOR SHARE` lock.
  - PG2 repository implementation remains independently testable. The application-facing wiring and atomic runtime cutover are implemented in PG4; no dual-write or production changes are introduced.
  - PG2 is complete. Preserve the existing API contracts; phase-transition business logic and outbox delivery remain later stages.

- [x] **PG3 — realtime, presence and event delivery.**
  - [x] Add a PostgreSQL outbox dispatcher using `PgListener` for wake-ups and periodic ordered polling as the recovery path. The dispatcher has no monotonic cursor, so late commits with lower identity IDs are not skipped.
  - [x] Persist successful greeting submissions in `event_outbox` in the same transaction as the greeting. The matching `pg_notify` is queued in that transaction and delivered by PostgreSQL only after commit.
  - [x] Broadcast only after commit, then mark the outbox row dispatched. The stable outbox ID is exposed as the SSE event ID; a crash between broadcast and marking can cause an at-least-once duplicate, while greeting upserts remain idempotent.
  - [x] Add campaign-scope validation and a generic SSE envelope conversion while preserving the current `greeting` event name and payload contract.
  - [x] Extend the PostgreSQL 18 probe for rollback/no-notify, committed notification, payload preservation, SSE envelope, campaign scoping, dispatch marking, no repeat after marking, polling recovery when NOTIFY is missed, and stable-ID replay across the crash window.
  - [x] Preserve process-local presence and existing WebSocket heartbeat behavior; extract and test the 30-second activity-expiry rule, including the exact boundary and disconnected participants.
  - [x] Retain the existing Playwright scenario `SSE reconnect reconciles greetings and campaign progress after a dropped connection`; reconnect continues to reconcile from API snapshots.
  - The PostgreSQL dispatcher is wired into the application SSE route in PG4. Do not dual-run two authoritative event sources.
  - Keep payloads campaign-scoped and privacy-safe. Do not add Redis unless a measured multi-instance requirement demonstrates PostgreSQL is insufficient.

- [x] **PG4 — application runtime cutover and RethinkDB code removal (final verification in progress).**
  - [x] Switch all runtime paths, background jobs and application-facing services to PostgreSQL; no dual-write or silent fallback.
  - [x] Wire transactional outbox events into the application SSE route, with ordered polling fallback when LISTEN/NOTIFY is unavailable.
  - [x] Remove RethinkDB dependencies, Store implementation, changefeeds, binaries and RethinkDB integration tests.
  - [x] Switch Docker Compose and Docker image to PostgreSQL 18 with a one-shot SQLx migration service.
  - [x] Update deployment scripts, API smoke-test wording and deployment documentation for PostgreSQL.
  - [ ] Verify Docker/Compose configuration and all application flows against the final branch.
  - [x] Keep the existing production deployment untouched; live deployment remains separately authorized.

- [ ] **PG5 — hardening and migration completion.**
  - Run concurrency and failure-injection tests for invitations, greeting submission, likes, campaign deletion and SSE delivery.
  - Verify indexes with representative query plans and add only evidence-based indexes.
  - Document backup/restore, migration execution, rollback limits and database recovery procedures.
  - Run the full CI matrix, Playwright suite and production-like Docker Compose smoke tests against PostgreSQL.
  - Mark the migration complete only when RethinkDB is absent from the application, CI and deployment configuration.

### PostgreSQL acceptance gates

- A fresh PostgreSQL instance can be initialized entirely from versioned migrations.
- All application persistence uses PostgreSQL; no RethinkDB runtime or dual-write remains.
- Database constraints protect uniqueness and referential integrity independently of frontend validation.
- Multi-row state changes use transactions; concurrency tests prove required invariants under parallel requests.
- SSE events are emitted only for committed changes, reconnects reconcile from API state, and ephemeral presence expires.
- Existing API/UI behavior and the full automated test suite remain green throughout the cutover.
- No production data, secrets, volumes or live services are changed by repository-only migration PRs.

## Campaign phases: writing → voting → presentation

The campaign phase model is a separate product workflow and does not replace the existing campaign lifecycle status (`active/deleting`). New campaigns start in `writing`; phase transitions are admin-only, forward-only and guarded by an expected-phase check under a PostgreSQL campaign-row lock and transaction. The writing → voting transition requires at least three submitted greetings; campaign creation remains valid for 1–35 participants.

- [x] **Stage 0 — contracts and implementation plan (documentation-only).** Align the API contract and ADR with the PostgreSQL runtime, transactional outbox, reusable invitation exchange and emergency reissue behavior. No application behavior changes.
- [ ] **PG5 prerequisite — PostgreSQL migration hardening.** Complete and merge PG5 acceptance work before implementing phase transitions in the application. Stage 0 documentation may be prepared independently; code-level phase work remains gated on PG5 completion.
- [ ] **Stage 1 — domain rule and transactional repository.** Add pure `plan_advance` rules and unit tests; implement `PgStore::advance_phase` under a campaign `FOR UPDATE` lock. In one transaction validate active status/expected phase/minimum three greetings, update phase, deactivate unused invitations, revoke their sessions and enqueue `phase_changed`.
- [ ] **Stage 2 — HTTP backend.** Add the admin+CSRF route, request/response DTOs, stable error codes (`PHASE_MISMATCH`, `ALREADY_FINAL`, `NOT_ENOUGH_GREETINGS` with `details.required/actual`) and HTTP/integration tests. Verify outbox delivery only after commit.
- [ ] **Stage 3 — admin controls.** Add the phase-appropriate advance button, disabled Writing state until three greetings, irreversible-action confirmation dialog, and stale-phase reconciliation.
- [ ] **Stage 4 — phase-specific participant experience.** Complete writing/voting experiences and anonymous voting projections.
- [ ] **Stage 5 — presentation experience.** Complete presentation, online roster and podium.
- [ ] **Stage 6 — hardening and end-to-end verification.** Cover concurrent advances (one winner), rollback/failure behavior, invitation/session cleanup, SSE/outbox recovery, privacy serialization and Playwright flows across all three phases.

Each stage is a separate pull request. Do not start a later stage until the preceding PR has been reviewed and merged or the user explicitly directs otherwise. PG5 must be complete before Stage 1. No production deployment or legacy-campaign data migration is included.

Decision details: [ADR 0001 — Campaign phases and safe transition](docs/adr/0001-campaign-phases.md). API shapes and phase-specific privacy rules: [API contracts](docs/API_CONTRACTS.md).

## Next execution sequence

1. Review the multi-campaign implementation and its integration coverage on main.
2. Keep deployment documentation aligned with the current Compose, Nginx and TLS configuration.
3. Treat live VPS inspection, deployment and production smoke tests as a separate operational task requiring explicit authorization.
4. Do not modify production services, secrets, volumes or persistent database data as part of repository-only development.
5. Mark live deployment complete only after separately authorized HTTPS, health, administrator login, campaign creation, invitation flow, greeting submission, SSE and persistence checks succeed.

## Separate technical-debt task

- [x] Fixed the `wasm-opt: Fatal: error parsing wasm` warning by pinning Binaryen 132.0.0 as a direct frontend dev dependency while retaining the existing Rollup plugin major version. The frontend CI build and Playwright suite pass, and the build log no longer contains the parsing warning.

## Architecture principles

- Backend data is authoritative for participant count, invitation status, greetings and progress.
- Frontend renders state and dispatches authorized API actions.
- SSE is a notification channel; reconnects reconcile against authoritative API state.
- Enforce one greeting per invitation/participant on the backend.
- Keep presentation mode separate from ordinary tree interaction.
- Keep Rust + Dominator + WebAssembly + Rollup as the frontend build pipeline.

## 11. Architecture refactoring (2026-11-29)

The detailed architecture baseline and entity ownership map are maintained in:

- [Architecture and dependency rules](docs/ARCHITECTURE.md)
- [Module/entity ownership map](docs/MODULES.md)
- [HTTP and realtime API contracts](docs/API_CONTRACTS.md)
- [Testing and merge gates](docs/TESTING.md)
- [Architecture decision records](docs/adr/)

Execution is intentionally incremental. The first implementation PRs are documentation-only; subsequent PRs introduce domain/API boundaries, extract backend features, split the Store facade internally, and then extract frontend features. Every code PR must preserve current API/UI behavior and pass the relevant CI checks. No production deployment is part of this refactor.
