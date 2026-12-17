# AegisBank backend

This Rust service stores synthetic USD portfolio activity in a MySQL-compatible double-entry ledger. It is not connected to a bank, card network or payment rail. Balances use integer minor units and are calculated from posted ledger entries.

## Runtime settings

The platform provides `DATABASE_URL`, `MANUS_PROJECT_ID`, `MANUS_JWT_SECRET`, `MANUS_OAUTH_PORTAL_URL` and `MANUS_OAUTH_API_URL`. `PORT` selects the listener when set. `AEGISBANK_ADMIN_EMAIL` is optional and should be configured only in the protected development environment. The service compares it with the email returned by Manus OAuth; when it is absent, all application roles are `customer`. Do not commit real values or print them in logs.

The service binds to `0.0.0.0`. Production uses `PORT` or defaults to `3000`; Preview uses `3001` when `APP_ENV=preview` or `development`. SQLx applies versioned migrations at startup. Migration `0002_designated_admin.sql` disables the former first-user bootstrap and resets its existing admin roles before allowlist-based assignment.

## Sign-in and permissions

Only the platform's Manus OAuth flow is supported. There is no email/password form or development login bypass. OAuth state is one-use and bound to a short-lived browser nonce. The application validates project-bound HS256 sessions, expiration and revocation. Mutating requests require a CSRF token and same-origin check.

The platform identity service is the authority for `openId`, name and email. A browser cannot submit its own role. Identity sync and existing-session authorization reconcile the stored application role against `AEGISBANK_ADMIN_EMAIL`; a missing setting fails closed. The first login no longer receives administrator access automatically.

## API surface

- `GET /_app/health`
- `GET /api/auth/me`, `POST /api/auth/start`, `GET /api/auth/callback`, `POST /api/auth/logout`
- `GET /api/dashboard`, `GET /api/accounts`, `GET /api/activity?limit=&cursor=`
- `GET /api/accounts/:id/statement?limit=&cursor=` (owner-scoped, paginated posted entries)
- `POST /api/transfers` with `{sourceAccountId,recipientAccountNumber,amountMinor,memo,idempotencyKey}`
- `GET /api/security`
- Administrator-only: `GET /api/admin/overview`, `GET /api/admin/accounts`, `POST /api/admin/accounts/:id/freeze`, `POST /api/admin/accounts/:id/unfreeze`, `GET /api/admin/audit`

Statement access is checked against the authenticated user's account ownership on every page. The CSV is assembled in the browser from those pages and quotes untrusted memo text so commas, quotes and newlines remain data. It also neutralizes spreadsheet formula prefixes.

Transfers validate account ownership and status, USD currency, amount, balance and limits inside a transaction. Both accounts are locked in deterministic ID order. A unique per-user idempotency key prevents a retry from posting twice. Every accepted transfer creates a balanced journal entry and audit record.

## Checks

```sh
cargo fmt --manifest-path Cargo.toml -- --check
cargo check --manifest-path Cargo.toml
cargo test --manifest-path Cargo.toml
```

The migration smoke test runs in CI against a dedicated local MySQL 8.4 service. To run it locally, create a disposable database named `aegisbank_ci` on loopback and set `AEGISBANK_TEST_DATABASE_URL`; the test refuses remote hosts and other database names.

The legacy-admin migration fixture and HTTP tests are intentionally ignored by plain `cargo test`. Run each HTTP test through an empty isolated database and a temporary API server from the project root:

```sh
manus-webdev-test run --empty-db --env AEGISBANK_ADMIN_EMAIL=allowlisted@example.test \
  --setup "cargo +1.97.1 test --locked --manifest-path backend/Cargo.toml --test designated_admin_migration -- --ignored" \
  --server "APP_ENV=preview PORT={{PORT}} cargo +1.97.1 run --manifest-path backend/Cargo.toml" \
  --health "/_app/health" -- \
  cargo +1.97.1 test --locked --manifest-path backend/Cargo.toml --test statement_http -- --ignored
```

The setup fixture and HTTP test both refuse to run outside `manus-webdev-test`. The flow verifies bootstrap-role revocation, statement pagination, cross-owner denial, stale-session role reconciliation, and malformed cursor handling. Never use the shared Preview database as a disposable test database. CI additionally runs `node backend/tests/oauth_flow.mjs` against a disposable local backend and a mock OAuth identity service. It verifies the callback exchange contract, identity creation, session cookie, nonce binding, one-time state, CSRF logout, and revocation. This does not verify the external platform's live OAuth portal, registered redirect URI, or production secrets. An independent security review is not claimed as verified.


The transfer race/idempotency test uses the same isolated harness pattern. CI also runs both HTTP test suites against a disposable local MySQL database with a loopback-only safety guard. For a manual harness run, execute the transfer test in a separate fresh session (do not reuse a database containing the previous test's fixtures):

```sh
manus-webdev-test run --empty-db \
  --setup "cargo +1.97.1 test --locked --manifest-path backend/Cargo.toml --test designated_admin_migration -- --ignored" \
  --server "APP_ENV=preview PORT={{PORT}} cargo +1.97.1 run --manifest-path backend/Cargo.toml" \
  --health "/_app/health" -- \
  cargo +1.97.1 test --locked --manifest-path backend/Cargo.toml --test transfer_concurrency -- --ignored
```

This test submits two concurrent transfers that each exceed the remaining source balance when combined, then checks that only one journal posts, a same-payload retry returns the original receipt, a changed-payload retry is rejected, and the final debit/credit balances remain correct. It is a regression test for the sandbox ledger only, not a real-money payment test.
