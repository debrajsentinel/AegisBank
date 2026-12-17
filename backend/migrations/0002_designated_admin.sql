-- The former first-login rule could grant administrator access to an unintended account.
-- Revoke existing bootstrap roles and leave the flag disabled; OAuth identity sync applies
-- the private AEGISBANK_ADMIN_EMAIL allowlist on the next authenticated sign-in.
UPDATE users SET role='customer' WHERE role='admin';
UPDATE app_settings SET setting_value='false' WHERE setting_key='admin_bootstrap_available';
