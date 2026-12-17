# AegisBank Security Review

**Review type:** Internal source-level review and automated regression coverage  
**Date:** 2026-12-17  
**Scope:** Rust/Axum API, OAuth callback/session flow, MySQL ledger and migrations, frontend API boundary, CI test design  
**Status:** Not an independent audit; not a production security certification

## Positive controls observed

- Platform OAuth is the only supported login path; no local password or development login bypass is present.
- OAuth state is stored as a hash, expires, is consumed once, and is bound to a short-lived HttpOnly browser nonce cookie.
- Session JWTs are HS256-validated, project-bound, time-limited, and checked against database session state and revocation.
- Application roles are server-side and reconciled against a configured administrator email allowlist; missing allowlist configuration fails closed.
- Mutating cookie-authenticated requests require a CSRF token and same-origin validation.
- Transfers use integer minor units, a transactional ledger, deterministic account-lock ordering, per-user serialization, idempotency, ownership/status/currency checks, and audit events.
- Statement reads are owner-scoped and paginated; CSV output neutralizes spreadsheet formula prefixes.
- CI uses a disposable MySQL service. The migration fixture and HTTP tests refuse non-loopback hosts and require the dedicated `aegisbank_ci` database when running in CI mode.

## Residual risks and required pre-production work

| Priority | Item | Required action |
|---|---|---|
| High | Live identity-provider integration is not verified | Register the exact production callback URL in the managed platform and complete a real sign-in, sign-out, expiry, and revocation test. The CI mock provider only validates the application's protocol handling. |
| High | No independent penetration test | Obtain an external review covering OAuth/session handling, authorization boundaries, CSRF, ledger concurrency, and deployment configuration. |
| High | Request-rate limiting is not implemented in this repository | Configure edge/platform limits for OAuth start/callback, session endpoints, and expensive reads; verify limits under load. |
| High | Reverse-proxy trust boundary | Confirm the managed ingress overwrites `X-Forwarded-Proto` and that the backend cannot be reached through an untrusted public path that lets clients spoof proxy headers. |
| Medium | TLS/HSTS behavior depends on the hosting ingress | Verify HTTPS-only access, secure cookie behavior, and HSTS at the deployed hostname. |
| Medium | Backup and restore are not exercised | Test database backup, point-in-time recovery, and restore procedures using a disposable environment. |
| Medium | Audit immutability is application-level | Restrict database credentials so the runtime application cannot update or delete audit records; define retention and export monitoring. |
| Medium | Load and denial-of-service testing is outstanding | Exercise concurrency, connection-pool exhaustion, slow requests, and bounded pagination at realistic test volumes. |
| Medium | Dependency vulnerability monitoring is not configured | Add automated Rust and JavaScript dependency advisory scanning and a reviewed update process. |

## Verification boundaries

The CI suite can establish repeatable behavior for the local mock provider and isolated synthetic ledger. It cannot establish the security of the managed OAuth provider, platform ingress, production secrets, database operations, or external payment systems. AegisBank remains a portfolio-only synthetic-funds demonstration and must not be represented as a real bank or used to hold or transfer real money.
