# AegisBank Threat Model

**Status:** baseline design; controls are not considered implemented until verified by tests and code review.

## System boundary

AegisBank is a web application on the managed Webdev platform. Browser sessions authenticate through Manus OAuth. The Rust API owns authorization and the MySQL database stores identities, accounts, journal transactions, ledger entries, audit events, OAuth state, and session revocation records. Vite is a development proxy only; production serves the built interface through the Rust application. No real bank/payment network is in scope.

## Assets to protect

| Asset | Security objective |
|---|---|
| Ledger journal and account balances | Integrity, atomicity, traceability, and no negative unauthorized transfers |
| OAuth project session and account identity | Authenticity, confidentiality, valid expiry, logout/revocation behavior |
| Customer records and account identifiers | Confidentiality and owner-scoped access |
| Admin capabilities | Least privilege and server-enforced authorization |
| Audit events | Append-only evidence with minimal sensitive data |
| Signing/database credentials | Server-only confidentiality; never exposed in source, logs, or browser bundles |
| Portfolio reputation | Clear disclosure that balances are synthetic and not deposits |

## Principal threat scenarios and controls

| Threat | Example | Planned controls / verification |
|---|---|---|
| Spoofing | Forged or expired session; OAuth callback CSRF | Verify HS256, `exp`, `appId`, nonce/state binding, one-time state; reject mismatched user identity |
| Tampering | Client changes amount, owner ID, role, or recipient | Server-owned identity/role; strict request validation; account ownership lookup; audit state changes |
| Repudiation | User denies a transfer | Durable transaction reference, balanced journal entries, append-only audit event, timestamped receipt |
| Information disclosure | IDOR reveals another customer's activity; secrets in logs | Per-resource authorization, minimal profile data, redacted errors/logs, negative access-control tests |
| Denial of service | OAuth callback floods, expensive account/activity scans | Bounded request/page sizes, indexed queries, request/transaction limits, safe timeouts; load testing remains required |
| Elevation of privilege | Customer calls admin route or races first-admin bootstrap | Server-side role gate, single-use bootstrap locked in MySQL, private project visibility, tests for non-admin denial |
| Transfer replay / race | Retry posts twice or simultaneous transfers overspend | Unique idempotency key, ordered row locks, in-transaction balance/limit checks, isolated concurrency tests |
| Cross-site request forgery | A malicious site submits cookie-authenticated transfer | Secure HttpOnly session, SameSite=None for embedded Preview, CSRF token plus Origin validation on mutations |
| XSS / unsafe rendering | Memo field injects markup into activity list | React text escaping, length/character limits, security headers, tests for untrusted memo rendering |
| Ledger imbalance | Partial write or incorrect debit/credit direction | InnoDB transaction, pre-commit balance invariant, unit and isolated database tests |

## Trust assumptions and residual risks

- Manus OAuth, Webdev ingress, managed database isolation, and platform secrets are trusted dependencies; their operational security is outside this repository.
- The first authenticated user receives one-time administrator bootstrap only while the portfolio site remains owner-private. Disable or replace this bootstrap before any public exposure.
- Development and publication share one managed database. Do not use it as a disposable test database or load real personal/financial data.
- In-memory controls are not global controls across multiple instances; any such control must be reviewed before scale-out.
- This project is not a licensed financial product. It has no KYC/AML or external payment controls and has not received independent penetration testing, compliance assessment, or operational review.

## Minimum security acceptance checks

1. Unauthenticated requests cannot retrieve accounts, balances, transfers, activity, or security data.
2. Customer A cannot read, freeze, transfer from, or inspect Customer B's accounts.
3. A non-admin receives a denial from every admin route, even if the UI is manipulated.
4. Invalid, expired, wrong-app, wrong-signature, and replayed OAuth states/sessions are rejected.
5. Two concurrent transfers cannot overspend; a repeated idempotency key posts at most once.
6. Every successful journal transaction balances and commits all rows atomically; rejected transfers leave no posted journal entries.
7. Browser-supplied roles/owners are ignored; SQL errors, tokens, emails, and DSNs are not logged.
