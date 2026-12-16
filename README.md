# AegisBank

**A security-first digital banking platform engineered in Rust and TypeScript.** AegisBank is a full-stack portfolio application built around a transactional double-entry ledger, real OAuth, strict account ownership, and auditable money movement. It is designed to demonstrate serious banking-software engineering; it is not a licensed bank and never handles real customer funds.

## What it does

AegisBank provides an authenticated customer banking console, synthetic USD accounts, ledger-derived balances, internal account-to-account transfers, transaction history, security events, and role-protected account operations. Transfers are validated and posted atomically, use integer minor units, include idempotency protection, and create balanced journal entries. Newly provisioned portfolio accounts receive clearly labelled synthetic opening funds; no external bank or payment network is connected.

## Technology

- **Rust / Axum / Tokio** for the API and transaction/domain layer.
- **TypeScript / React / Vite** for the responsive banking console.
- **SQLx / MySQL** for persistent application records and InnoDB transactions. The managed project database is MySQL-compatible.
- **Manus OAuth** for actual identity; there is no simulated Preview login or hardcoded user.
- **Docker** multi-stage build for the production-style container contract.

See [architecture.md](architecture.md) for the service boundaries and [requirements.md](requirements.md) for product and ledger invariants.

## Local development

Requirements: Rust stable, Node.js 22+, pnpm 11, and a MySQL-compatible database. In the managed project environment, `DATABASE_URL` and platform OAuth settings are injected automatically; never commit them or copy them to browser configuration.

```sh
pnpm install --frozen-lockfile
pnpm dev
```

Vite serves the interface on port 3000 and proxies `/api` to the Rust service on port 3001. Do not run migrations or write tests against the shared managed database. Use the isolated test utility for migration, integration, and end-to-end writes:

```sh
manus-webdev-test run --empty-db --setup "cargo run --manifest-path backend/Cargo.toml -- migrate" -- cargo test --manifest-path backend/Cargo.toml
```

Available checks:

```sh
pnpm check
pnpm test
pnpm build
```

## Security posture and limitations

AegisBank uses actual OAuth identity and server-side authorization. Its engineering controls include ledger balance invariants, transaction-scoped account locking, idempotency, audit events, explicit portfolio-fund disclosures, and isolated database tests. These are application safeguards, not evidence of regulatory certification or an independent security audit.

This repository does not provide real deposits, withdrawals, ACH/SWIFT, payment cards, KYC/AML decisions, or a connection to a financial institution. Do not enter real banking credentials or treat synthetic balances as money. Operating a real financial product requires the appropriate licensed partners, jurisdiction-specific legal/compliance work, production operations, and independent security review.
