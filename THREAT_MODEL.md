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
| Statement export injection | A memo contains spreadsheet formula syntax or delimiter characters | Export only owner-scoped statement pages, quote CSV cells, neutralize formula prefixes, and test hostile memo strings |
| Denial of service | OAuth callback floods, expensive account/activity scans | Bounded request/page sizes, indexed queries, request/transaction limits, safe timeouts; load testing remains required |
| Elevation of privilege | Customer calls an admin route or spoofs a different user's email; a previously authorized admin remains active after an allowlist change | Server-side role gate; role reconciled from the platform-returned identity against a protected allowlist during identity sync and session authorization; no first-user bootstrap; tests for missing, mismatched and matching identities |
| Transfer replay / race | Retry posts twice or simultaneous transfers overspend | Unique idempotency key, ordered row locks, in-transaction balance/limit checks, isolated concurrency tests |
| Cross-site request forgery | A malicious site submits cookie-authenticated transfer | Secure HttpOnly session, SameSite=None for embedded Preview, CSRF token plus Origin validation on mutations |
| XSS / unsafe rendering | Memo field injects markup into activity list | React text escaping, length/character limits, security headers, tests for untrusted memo rendering |
| Ledger imbalance | Partial write or incorrect debit/credit direction | InnoDB transaction, pre-commit balance invariant, unit and isolated database tests |

## Automated verification coverage

- Rust unit tests cover project-bound JWT validation, allowlist role selection, the gateway CSRF HMAC, same-origin validation, OAuth-state encoding/decoding, and ledger amount/balance/limit rules. CI also exercises the complete application OAuth callback against a local mock provider, then verifies session authorization, one-time state, nonce binding, CSRF logout, and session revocation.
- CI runs the schema migrations twice against a fresh, disposable MySQL 8.4 database and checks required tables, InnoDB ledger tables, the unique transfer-idempotency index, and disabled first-login administrator bootstrap.
- CI executes isolated HTTP tests for statement ownership/pagination, legacy administrator revocation, concurrent overspend attempts, idempotent replay, changed-payload rejection, and final ledger balances against a disposable loopback-only MySQL database and temporary API server. The same tests can be run with `manus-webdev-test`; neither path uses the shared Preview database.
- These tests improve regression coverage; they do not establish that the external Manus OAuth provider configuration is correct or that the application is production-secure.

## Trust assumptions and residual risks

- Manus OAuth, Webdev ingress, managed database isolation, and platform secrets are trusted dependencies; their operational security is outside this repository.
- The administrator email allowlist is a protected development setting. A missing setting grants no administrator role, and an allowed account must sign in through Manus OAuth before the role is assigned.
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
