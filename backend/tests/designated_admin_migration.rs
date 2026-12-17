use sqlx::mysql::MySqlPoolOptions;

#[tokio::test]
#[ignore = "run only as manus-webdev-test setup against its empty isolated database"]
async fn seed_legacy_first_user_admin_before_startup() {
    let database_url = std::env::var("DATABASE_URL").expect("isolated DATABASE_URL");
    if std::env::var("AEGISBANK_CI_TEST_ACTIVE").as_deref() == Ok("1") {
        let parsed = url::Url::parse(&database_url).expect("valid isolated CI database URL");
        assert!(
            matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1")),
            "CI integration tests may only use a loopback MySQL host"
        );
        assert_eq!(
            parsed.path().trim_start_matches('/'),
            "aegisbank_ci",
            "CI integration tests require the dedicated aegisbank_ci database"
        );
    } else {
        assert_eq!(
            std::env::var("MANUS_WEBDEV_TEST_ACTIVE").as_deref(),
            Ok("1"),
            "legacy migration fixture must run inside manus-webdev-test",
        );
    }
    let pool = MySqlPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .expect("connect to isolated database");

    // Create the original schema without a SQLx migration-history row so application startup
    // will apply both migrations to a database that contains a former bootstrap administrator.
    for statement in include_str!("../migrations/0001_initial.sql").split(';') {
        let statement = statement.trim();
        if !statement.is_empty() {
            sqlx::query(statement)
                .execute(&pool)
                .await
                .expect("create isolated version-1 schema");
        }
    }
    let has_migration_history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=DATABASE() AND table_name='_sqlx_migrations'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect migration history table");
    if has_migration_history > 0 {
        sqlx::query("DELETE FROM _sqlx_migrations")
            .execute(&pool)
            .await
            .expect("reset migration history in isolated test database");
    }
    sqlx::query("UPDATE app_settings SET setting_value='true' WHERE setting_key='admin_bootstrap_available'")
        .execute(&pool)
        .await
        .expect("restore legacy bootstrap flag for migration fixture");

    sqlx::query("INSERT INTO users (id,open_id,display_name,email,role) VALUES ('10000000-0000-4000-8000-000000000001','legacy-first-user','Legacy Admin','legacy@example.test','admin')")
        .execute(&pool)
        .await
        .expect("seed former first-login administrator");

    let legacy_role: String =
        sqlx::query_scalar("SELECT role FROM users WHERE open_id='legacy-first-user'")
            .fetch_one(&pool)
            .await
            .expect("verify legacy administrator fixture");
    let bootstrap_flag: String = sqlx::query_scalar(
        "SELECT setting_value FROM app_settings WHERE setting_key='admin_bootstrap_available'",
    )
    .fetch_one(&pool)
    .await
    .expect("verify legacy bootstrap fixture");
    assert_eq!(legacy_role, "admin");
    assert_eq!(bootstrap_flag, "true");
}
