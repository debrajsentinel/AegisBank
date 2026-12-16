# AegisBank Rust backend

This backend is a portfolio application service, not a bank. It records synthetic USD portfolio funds in a double-entry MySQL ledger; it does not connect to a bank, card network, payment rail, or real-money account. Balances are integer minor units and are derived from posted ledger entries.

## Runtime configuration

Required environment variables:

- `DATABASE_URL`: managed MySQL-compatible database connection string. Never print or commit its value.
- `MANUS_PROJECT_ID` and `MANUS_JWT_SECRET`: platform project identity and HS256 signing secret.
- `MANUS_OAUTH_PORTAL_URL` and `MANUS_OAUTH_API_URL`: Manus OAuth portal/API base URLs.
- `PORT`: listener port when supplied.

The service binds `0.0.0.0`. Production uses `PORT`, defaulting to `3000`. For Preview development, set `APP_ENV=preview` to default to `3001`; `APP_ENV=development` also selects `3001`. `PORT` always takes precedence. The Vite development server should proxy `/api` to this listener. In production, the backend serves the built frontend from `dist/` as a fallback.

At startup, SQLx applies additive, versioned migrations from `migrations/`. The code is configured for the managed MySQL-compatible database. Do not use the shared Preview/published database as a disposable test database and do not manually test-write to it.

## OAuth and browser security

Only the real Manus OAuth authorization-code flow is supported; there is no development login or fake-user bypass. `POST /api/auth/start` requires a same-origin browser request and uses the browser-visible `Origin` to construct the absolute `/api/auth/callback` URL. It sends `appId`, `redirectUri`, base64url JSON `state` (including redirect URI and nonce), and `responseType=code` to `/app-auth`. State is bound to a random, single-use HttpOnly cookie and an expiring, single-use database record. The callback exchanges the authorization code at `ExchangeToken`, verifies the identity at `GetUserInfo`, and creates a project-bound HS256 session. Session cookies are named exactly `webdev_app_session` and use `HttpOnly; Secure; SameSite=None; Path=/`.

Protected APIs validate JWT signature, expiration, project `appId`, non-empty `openId`, revocation state, and the persisted session. Cookie-authenticated mutations require both a matching `x-csrf-token` from `/api/auth/me` and a same-origin `Origin` check. Logs avoid OAuth query strings and do not record credentials, tokens, emails, or DSNs. The application emits baseline CSP and browser security headers; the hosting platform must retain its appropriate embedding policy for its Preview frame.

The first genuine OAuth identity may atomically consume `admin_bootstrap_available` and become the initial application admin. This is strictly a **private-owner portfolio bootstrap**, not safe for an openly public site: deploy only where first-user capture is controlled, or set the flag to `false` before exposing the app. Roles are stored and enforced server-side; team membership and client claims do not grant admin rights.

## API surface

- `GET /_app/health` (unauthenticated readiness and dependency status)
- `GET /api/auth/me`, `POST /api/auth/start`, `GET /api/auth/callback`, `POST /api/auth/logout`
- `GET /api/dashboard`, `GET /api/accounts`, `GET /api/activity?limit=&cursor=`
- `POST /api/transfers` with `{sourceAccountId,recipientAccountNumber,amountMinor,memo,idempotencyKey}`
- `GET /api/security`
- Admin-only: `GET /api/admin/overview`, `GET /api/admin/accounts`, `POST /api/admin/accounts/:id/freeze`, `POST /api/admin/accounts/:id/unfreeze`, `GET /api/admin/audit`

Errors have the `{error:{code,message}}` shape. Transfers authorize account ownership, reject inactive/unsupported-currency accounts, enforce positive amounts, synthetic-funds availability and configured per-account limits, lock both account IDs deterministically inside InnoDB transactions, and atomically post balanced entries and audit data. Per-user transfer serialization and a unique scoped idempotency key prevent duplicate posts; a key reused with a different payload receives a conflict. Opening balances are synthetic-only and originate from a balanced `opening_funding` journal against the system equity account.

## Checks and tests

From this directory:

```sh
cargo fmt --all -- --check
cargo check
cargo test
```

The included unit tests are database-free and cover positive integer amounts, balanced ledgers, transfer limits, and project-bound session claims. Any future migration/integration test that writes or migrates data must use `manus-webdev-test run --empty-db --setup ...`; never point such tests at the managed shared database. Configure the platform's actual OAuth URLs and callback registration before attempting an end-to-end sign-in. This codebase is not a licensed bank or production financial service and has not undergone independent security, compliance, or penetration testing.
