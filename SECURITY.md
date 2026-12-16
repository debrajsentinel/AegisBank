# Security Policy

AegisBank is a portfolio application that uses synthetic funds. It is not a bank, payment provider, or place to enter real financial credentials or personal banking data.

## Reporting a vulnerability

Please do not publicly disclose an exploitable issue or submit real customer information. Contact the project owner privately through the channel where you received this repository and include a concise reproduction, affected component, and potential impact. Do not include OAuth tokens, session cookies, database connection strings, or other secrets in a report.

## Safe testing

Only test an instance and data store you control. Do not scan third-party systems, attempt to access other users' accounts, or send real transactions. Database writes, migrations, and full-stack tests must use the project's isolated test environment; the managed Preview and published app share persistent data.

## Scope and limitations

This project demonstrates security engineering practices but has not been independently audited or certified. It intentionally excludes real deposits, withdrawals, payment rails, KYC/AML decisions, and regulated banking operations. Before any use beyond a portfolio, obtain a qualified security review, remove or explicitly provision the initial admin bootstrap, and complete all legal, regulatory, privacy, infrastructure, and incident-response requirements for the relevant jurisdiction.
