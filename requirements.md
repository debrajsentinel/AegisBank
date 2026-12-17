# AegisBank — Product Requirements

## Product goal

Build a complete, functional digital-banking software application suitable for a serious engineering portfolio. It must be a working full-stack product with persistent data and real application behavior, not a static design, clickable prototype, or fake transaction demo. The portfolio environment uses synthetic funds only; no real money or bank/payment network is involved.

## Technology and platform constraints

- Use Rust for the backend because it is a production-grade systems language with strong type and memory-safety guarantees; do not select a language only because it is difficult.
- Use TypeScript/React for the web interface.
- Use the managed MySQL-compatible database required by this project environment (rather than PostgreSQL, which this managed service does not provide).
- Authenticate with the platform's real Manus OAuth flow; do not add a simulated user or development authentication bypass.
- Store private user, account, ledger, audit, and session state on the server/database; never ship secrets to the browser.

## Functional scope

1. Sign in/out using Manus OAuth, persist the provider-returned identity, and enforce permissions on the backend. Administrator access is limited to the identity email in the server-side development allowlist; missing configuration grants no admin role.
2. Create and manage a customer's synthetic checking/savings accounts; show account status and a ledger-derived available balance.
3. Execute internal account-to-account transfers with validation, ownership checks, positive amounts, supported currency checks, sufficient funds, limits, idempotency, and a durable receipt.
4. Show paginated/filterable account activity and let an account owner export a paginated CSV statement from persisted ledger records.
5. Write an auditable event for material security and banking actions; keep the log append-only through application operations.
6. Provide a security center and admin operations for account/transaction review, account freeze/unfreeze, and audit search, with strict server-side role checks.
7. Include explicit portfolio/synthetic-money disclosures; never imply that this is a licensed bank or that balances can be withdrawn as real currency.
8. Provide responsive, accessible UI states for loading, no data, validation, success, and recoverable errors.

## Banking and security invariants

- Represent money as integer minor units (for example cents); do not use floating-point arithmetic.
- Every posted journal transaction balances debits and credits and persists atomically.
- Account balances are computed from the ledger rather than trusted from a client or an unverified mutable balance field.
- Transfers lock affected accounts consistently and re-check state/funds/limits inside the database transaction to prevent races and overdrafts.
- Duplicate submission with the same idempotency key cannot post twice.
- Customers may access only their own accounts and records; admins use an explicit role reconciled against the provider-returned identity email. Frontend state, client claims and platform team roles never grant administrator access.
- First-login administrator bootstrap is disabled. The development identity allowlist is stored outside source control, and no administrator is created when it is missing.
- Audit entries omit credentials, OAuth tokens, and unnecessary personal information.
- Database mutations, schema migration tests, and full-stack E2E tests run against an isolated test database, never as disposable writes to the shared managed database.

## Excluded scope

No real deposits/withdrawals, ACH/SWIFT/card network, external payment-provider integration, real KYC/AML determinations, or claim of regulatory approval. These require licensed partners, jurisdiction-specific compliance, independent security work, and operational controls beyond a portfolio codebase.

## Acceptance criteria

- The app runs in the managed Preview and has a coherent end-to-end user journey backed by the real application API and persistent managed database.
- OAuth, role checks, ledger arithmetic, transfer concurrency/idempotency, and audit behavior have automated tests; migration and write tests use the isolated test utility.
- The Rust backend and TypeScript frontend have diagnostics configured and clean targeted checks.
- The project includes reproducible migrations, production Docker/build configuration, security/architecture documentation, and a professional README with setup and limitations.
- The handoff distinguishes implemented and verified behavior from items that still need an external provider, licensing, penetration test, or production operational review.
