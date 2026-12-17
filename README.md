# AegisBank

AegisBank is a banking-workflow portfolio application. The Rust service owns identity mapping, account access and ledger writes. The React interface shows accounts, transfers, statements and security activity. All balances are synthetic USD; the app has no connection to a bank or payment network.

## What works in the sandbox

- Sign-in through Manus OAuth, with server-side sessions and role checks.
- Checking and savings accounts with balances calculated from posted ledger entries.
- Internal transfers between different portfolio users, with a review step, ownership checks, limits, idempotency and a durable receipt.
- Paginated activity and account-scoped CSV statement exports.
- A security view for recent sign-ins and active sessions.
- Restricted account freeze/unfreeze controls and an audit view for the designated administrator.

Opening balances are recorded as synthetic entries against a system ledger account. Transfers stay inside this application. The interface labels the funds and does not offer withdrawals or external payments.

## Stack

- Rust, Axum and Tokio for the API and transaction rules.
- TypeScript, React and Vite for the web client.
- SQLx and MySQL-compatible InnoDB for persistent records and atomic ledger transactions.
- Manus OAuth for identity; there is no fake Preview user or password login.
- A multi-stage Docker build for the container contract.

The design and data boundaries are described in [architecture.md](architecture.md) and [requirements.md](requirements.md). The security assumptions and remaining review work are in [THREAT_MODEL.md](THREAT_MODEL.md).

## Run locally

You need Rust 1.97.1, Node.js 22+, pnpm 11 and a MySQL-compatible database. Copy `backend/.env.example` to a local-only file and fill the platform and database values through a protected environment manager. Never put credentials in the browser bundle or commit them.

```sh
pnpm install --frozen-lockfile
pnpm dev
```

Vite serves the interface on port 3000 and forwards `/api` to the Rust service on port 3001. The server applies versioned migrations when it starts. The managed Preview database is shared with the site's other runtime uses; do not use it for migration experiments, test transfers or disposable records.

## Administrator access

First-login administrator bootstrap is disabled. An administrator is assigned only when the identity returned by Manus OAuth matches the server-side `AEGISBANK_ADMIN_EMAIL` setting. If the setting is absent, every account has the customer role. The setting belongs in the development environment's protected settings and is not committed to this repository. A migration resets roles created by the earlier first-user bootstrap; the designated account receives administrator access on its next successful sign-in.

## Checks

```sh
pnpm check
pnpm test
pnpm build
cargo build --manifest-path backend/Cargo.toml --release --locked
```

CI starts a disposable MySQL 8.4 service and runs a migration smoke test against the dedicated `aegisbank_ci` database. The test refuses non-loopback hosts and any other database name. Locally, set `AEGISBANK_TEST_DATABASE_URL` only when you have created that same dedicated local test database; otherwise the migration smoke test skips safely.

CI also runs an OAuth callback end-to-end smoke test against a local mock identity provider, including session creation, nonce mismatch, state replay, CSRF logout, and revocation. This verifies the application's callback contract but does not replace a live round trip against the managed platform identity provider. The isolated HTTP statement and transfer tests remain ignored by ordinary `pnpm test`; CI runs them against its disposable loopback-only `aegisbank_ci` database and temporary API server. Manual runs can use `manus-webdev-test` as documented in [backend/README.md](backend/README.md). OAuth callback setup still depends on the platform's actual redirect configuration. A full live OAuth round trip and an independent security assessment have not been verified here.

## Scope

This repository contains a sandbox application, not a licensed bank or a production financial service. It does not provide real deposits, withdrawals, ACH/SWIFT, payment cards, KYC/AML decisions or real-money movement. Do not enter real banking credentials or treat a displayed balance as money. A live financial product would need licensed partners, legal and compliance review, operational controls and independent security testing.


## Security review

See [SECURITY_REVIEW.md](SECURITY_REVIEW.md) for the internal review scope, positive controls, and pre-production blockers. It is not an independent audit.
