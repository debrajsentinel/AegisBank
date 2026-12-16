-- Additive, repeatable initial schema. All money is signed integer minor units.
CREATE TABLE IF NOT EXISTS users (
    id CHAR(36) NOT NULL PRIMARY KEY,
    open_id VARCHAR(191) NOT NULL UNIQUE,
    display_name VARCHAR(191) NOT NULL,
    email VARCHAR(320) NOT NULL,
    role VARCHAR(16) NOT NULL DEFAULT 'customer',
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    CONSTRAINT chk_users_role CHECK (role IN ('customer','admin'))
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS app_settings (
    setting_key VARCHAR(100) NOT NULL PRIMARY KEY,
    setting_value VARCHAR(500) NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB;
INSERT IGNORE INTO app_settings (setting_key, setting_value) VALUES
    ('admin_bootstrap_available', 'true'),
    ('synthetic_opening_checking_minor', '250000'),
    ('synthetic_opening_savings_minor', '100000'),
    ('daily_transfer_limit_minor', '1000000'),
    ('single_transfer_limit_minor', '500000');

CREATE TABLE IF NOT EXISTS ledger_accounts (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_user_id CHAR(36) NULL,
    account_number VARCHAR(32) NOT NULL UNIQUE,
    account_type VARCHAR(20) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'active',
    currency CHAR(3) NOT NULL DEFAULT 'USD',
    is_system BOOLEAN NOT NULL DEFAULT FALSE,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    INDEX idx_accounts_owner (owner_user_id, created_at),
    CONSTRAINT fk_accounts_owner FOREIGN KEY (owner_user_id) REFERENCES users(id),
    CONSTRAINT chk_accounts_status CHECK (status IN ('active','frozen','closed')),
    CONSTRAINT chk_accounts_type CHECK (account_type IN ('checking','savings','system'))
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS journal_transactions (
    id CHAR(36) NOT NULL PRIMARY KEY,
    reference VARCHAR(40) NOT NULL UNIQUE,
    kind VARCHAR(24) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'posted',
    amount_minor BIGINT NOT NULL,
    currency CHAR(3) NOT NULL,
    memo VARCHAR(240) NOT NULL DEFAULT '',
    created_by_user_id CHAR(36) NULL,
    idempotency_key VARCHAR(128) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY uq_transfer_idempotency (created_by_user_id, idempotency_key),
    INDEX idx_journal_created (created_at),
    CONSTRAINT fk_journal_creator FOREIGN KEY (created_by_user_id) REFERENCES users(id),
    CONSTRAINT chk_journal_amount CHECK (amount_minor > 0),
    CONSTRAINT chk_journal_status CHECK (status IN ('posted','reversed','pending'))
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS ledger_entries (
    id CHAR(36) NOT NULL PRIMARY KEY,
    journal_transaction_id CHAR(36) NOT NULL,
    account_id CHAR(36) NOT NULL,
    side VARCHAR(8) NOT NULL,
    amount_minor BIGINT NOT NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    INDEX idx_entries_account (account_id, created_at, id),
    INDEX idx_entries_journal (journal_transaction_id),
    CONSTRAINT fk_entries_journal FOREIGN KEY (journal_transaction_id) REFERENCES journal_transactions(id),
    CONSTRAINT fk_entries_account FOREIGN KEY (account_id) REFERENCES ledger_accounts(id),
    CONSTRAINT chk_entries_side CHECK (side IN ('debit','credit')),
    CONSTRAINT chk_entries_amount CHECK (amount_minor > 0)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS audit_events (
    id CHAR(36) NOT NULL PRIMARY KEY,
    actor_user_id CHAR(36) NULL,
    event_type VARCHAR(64) NOT NULL,
    entity_type VARCHAR(40) NOT NULL,
    entity_id VARCHAR(64) NULL,
    details_json JSON NOT NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    INDEX idx_audit_actor_created (actor_user_id, created_at),
    INDEX idx_audit_created (created_at),
    CONSTRAINT fk_audit_actor FOREIGN KEY (actor_user_id) REFERENCES users(id)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS oauth_states (
    state_hash CHAR(64) NOT NULL PRIMARY KEY,
    nonce_hash CHAR(64) NOT NULL,
    redirect_uri VARCHAR(2048) NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    consumed_at DATETIME(6) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    INDEX idx_oauth_expires (expires_at)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS user_sessions (
    jti CHAR(36) NOT NULL PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    expires_at DATETIME(6) NOT NULL,
    revoked_at DATETIME(6) NULL,
    INDEX idx_sessions_user (user_id, created_at),
    CONSTRAINT fk_sessions_user FOREIGN KEY (user_id) REFERENCES users(id)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS revoked_sessions (
    jti CHAR(36) NOT NULL PRIMARY KEY,
    revoked_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    expires_at DATETIME(6) NOT NULL,
    INDEX idx_revoked_expires (expires_at)
) ENGINE=InnoDB;
