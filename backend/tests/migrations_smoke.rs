use sqlx::mysql::MySqlPoolOptions;
use url::Url;

#[tokio::test]
async fn fresh_mysql_database_applies_all_migrations_and_keeps_admin_bootstrap_disabled() {
    let database_url = match std::env::var("AEGISBANK_TEST_DATABASE_URL") {
        Ok(value) => value,
        Err(_) => {
            eprintln!("skipping migration smoke test: AEGISBANK_TEST_DATABASE_URL is not set");
            return;
        }
    };

    // Deliberately refuse remote hosts and unexpected database names. This test is destructive
    // only in the sense that it creates the schema in this dedicated local CI database.
    let parsed = Url::parse(&database_url).expect("valid test database URL");
    assert!(
        matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1")),
        "migration smoke tests may only use a loopback MySQL host"
    );
    assert_eq!(
        parsed.path().trim_start_matches('/'),
        "aegisbank_ci",
        "migration smoke tests require the dedicated aegisbank_ci database"
    );

    let pool = MySqlPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .expect("connect to dedicated CI MySQL database");

    let migrator = sqlx::migrate!("./migrations");
    migrator
        .run(&pool)
        .await
        .expect("apply all AegisBank migrations");
    // A second run must be a no-op, not a destructive reinitialization.
    migrator
        .run(&pool)
        .await
        .expect("re-running migrations must be safe");

    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=DATABASE() AND table_name IN ('users','app_settings','ledger_accounts','journal_transactions','ledger_entries','audit_events','oauth_states','user_sessions','revoked_sessions')",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect migrated tables");
    assert_eq!(tables, 9, "all required tables must exist");

    let bootstrap: String = sqlx::query_scalar(
        "SELECT setting_value FROM app_settings WHERE setting_key='admin_bootstrap_available'",
    )
    .fetch_one(&pool)
    .await
    .expect("read administrator bootstrap setting");
    assert_eq!(
        bootstrap, "false",
        "first-login administrator bootstrap must remain disabled"
    );

    let idempotency_index: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.statistics WHERE table_schema=DATABASE() AND table_name='journal_transactions' AND index_name='uq_transfer_idempotency' AND non_unique=0",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect idempotency uniqueness constraint");
    assert!(idempotency_index > 0, "transfer idempotency must be unique");

    let engines: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=DATABASE() AND table_name IN ('ledger_accounts','journal_transactions','ledger_entries') AND engine='InnoDB'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect ledger storage engines");
    assert_eq!(engines, 3, "ledger tables must use transactional InnoDB");

    pool.close().await;
}
