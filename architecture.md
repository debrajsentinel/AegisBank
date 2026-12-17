# AegisBank — Architecture & Design

## Scope and stack

AegisBank is a complete, runnable portfolio banking application, not a static mockup. It uses synthetic portfolio funds and an internal ledger only; it does not hold real customer money or connect to bank/payment networks. The managed Webdev database is MySQL-compatible, so the earlier PostgreSQL idea is replaced with the supported MySQL service.

- **Backend:** Rust stable, Axum, Tokio, SQLx/MySQL, Serde, `tracing`.
- **Frontend:** TypeScript, React, Vite; client code calls only same-origin API routes.
- **Persistence:** managed MySQL, InnoDB transactions, versioned additive migrations.
- **Development:** Vite on the Preview port (3000) proxies `/api` to the Rust API; one managed foreground dev command starts both processes.
- **Production:** multi-stage Docker build compiles the TypeScript assets and Rust API; Rust serves the compiled SPA and `/api` from one listener, honors `PORT`, and exposes an unauthenticated readiness route.

## Application boundaries

1. **Identity and access:** use the platform's Manus OAuth authorization-code flow; bind OAuth state to a single-use browser nonce; validate HS256 project sessions against `MANUS_JWT_SECRET`, `MANUS_PROJECT_ID`, `exp`, and `openId`; synchronize identity from the platform service. Keep application role (`customer` / `admin`) separate from platform team membership. Only the provider-returned identity email in the protected development allowlist can receive admin; existing sessions are reconciled against that policy too, and missing configuration fails closed. Never trust a client-supplied role.
2. **Ledger:** use signed-by-side, positive integer minor-unit amounts, never floating-point currency. Every posted journal transaction must balance (sum of debits equals sum of credits), contain at least two entries, and commit atomically. Customer balance is derived from ledger entries. Internal transfers lock accounts in deterministic ID order, re-check ownership/status/funds/limits inside the transaction, and enforce a unique idempotency key.
3. **Operations:** append-only application audit events for authentication, account changes, transfer lifecycle, admin actions, and risk decisions. Do not log tokens, secrets, full payment identifiers, or unnecessary PII. Readiness reports dependency status without exposing DSNs or credentials.
4. **Data:** database migrations are repeatable/versioned and additive by default. Tests that write data, apply migrations, or run full-stack flows use `manus-webdev-test`; the shared managed database is never used as a disposable test database.
5. **Security:** enforce authorization on the server for every account/transfer/resource; validate inputs and request origins; use CSRF protection for cookie-authenticated mutations; set HttpOnly, Secure, SameSite=None session cookies for the embedded HTTPS Preview; use content-security and security headers; redact errors; add targeted tests for authorization and ledger invariants.

## Planned product surfaces

- Overview with customer-owned accounts, balances derived from the ledger, recent activity, and security status.
- Accounts with account number, currency, status, and a filtered transaction statement.
- Account-owner CSV statement export, assembled from paginated ledger entries and protected against spreadsheet formula cells.
- Internal transfer form with recipient/account validation, limits, idempotency, confirmation, risk checks, and a final receipt.
- Activity feed with search/filtering and auditable transaction details.
- Security center for recent sign-ins, active sessions, and security events.
- Admin operations for customer/account review, account freeze/unfreeze, transaction review, and audit search, guarded by a server-enforced application role.

New portfolio users receive a clearly labelled synthetic balance through a balanced opening journal entry; this is real persisted application state but not real money. Synthetic USD is the initial display currency. There are no external transfers, cards, KYC, or regulated banking claims.

## Build workflow

1. Establish architecture/requirements and the repo/toolchain; configure Rust and TypeScript diagnostics.
2. Implement the Rust workspace, typed API errors, health/readiness, auth/OAuth, schema/migrations, and domain services.
3. Add ledger/account/transfer rules, audit records, risk controls, role-aware admin operations, and domain tests.
4. Build the complete responsive React/TypeScript banking console with real API data and explicit loading/error/empty states.
5. Add isolated MySQL migration/integration/E2E tests, security tests, Docker production build contract, security documentation, and verify Preview/API behavior.
6. Review the completed product and preserve it in the canonical project repository; publishing remains a separate user choice.

## Design direction

Style options considered (tail-sampled probability estimates):
- Swiss private-bank editorial with calm ivory surfaces and evergreen controls — **0.08** (selected).
- Dark quant-terminal with luminous teal data traces — **0.05**.
- Warm neo-brutalist community-credit-union interface — **0.03**.

**Design movement:** contemporary Swiss financial editorial: precise typography, restrained geometry, and visible evidence for important money actions.

**Core principles:** clarity before decoration; disclose the state and consequence of every transfer; use consistent numeric alignment; make risk and security controls visible without alarmism.

**Color philosophy:** warm ivory communicates transparency, deep evergreen anchors trust, and a single mint accent marks secure or successful actions. Amber and muted red are reserved for review and destructive states.

**Layout paradigm:** persistent slim navigation rail, a wide primary work surface, and a contextual side panel for activity or risk information; avoid a centered pile of generic cards.

**Signature elements:** an Aegis double-entry shield/ledger mark; fine ledger rules that connect balance summaries to activity; aligned tabular figures and crisp transaction-state chips.

**Interaction philosophy:** transfers are deliberate, reviewable steps; show amount, recipient, fee (zero in the internal sandbox), and remaining balance before confirmation. No action is communicated by color alone.

**Animation:** brief 140–220 ms transitions for panels and status changes; respect reduced-motion settings; no confetti or motion that obscures financial state.

**Typography system:** a highly legible sans-serif for interface copy paired with tabular monospace numerals for amounts, references, and timestamps. Use a compact but generous hierarchy with strong labels and subdued supporting text.

**Brand essence:** a security-first digital banking platform that makes ledger integrity visible; precise, calm, accountable.

**Brand voice:** direct and reassuring, never claiming deposits are real. Example lines: “Every transfer is checked before it posts.” “Portfolio funds only — no external bank connection.”

**Wordmark & logo:** custom A-shaped shield built from two balanced ledger columns joined by a fine center line; use as a compact mark beside the AegisBank wordmark.

**Signature brand color:** evergreen `#167A63`.
