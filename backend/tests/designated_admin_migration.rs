use sqlx::mysql::MySqlPoolOptions;

#[tokio::test]
#[ignore = "run only as manus-webdev-test setup against its empty isolated database"]
async fn seed_legacy_first_user_admin_before_startup() {
    assert_eq!(
        std::env::var("MANUS_WEBDEV_TEST_ACTIVE").as_deref(),
        Ok("1"),
        "legacy migration fixture must run inside manus-webdev-test",
    );
    let database_url = std::env::var("DATABASE_URL").expect("isolated DATABASE_URL");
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
