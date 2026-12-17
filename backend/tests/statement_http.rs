use chrono::{Duration, Utc};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use reqwest::{header, StatusCode};
use serde_json::{json, Value};
use sqlx::{mysql::MySqlPoolOptions, MySqlPool};
use uuid::Uuid;

async fn seed_user(pool: &MySqlPool, name: &str, email: &str) -> (String, String) {
    let user_id = Uuid::new_v4().to_string();
    let open_id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO users (id,open_id,display_name,email,role) VALUES (?,?,?,?,'customer')",
    )
    .bind(&user_id)
    .bind(&open_id)
    .bind(name)
    .bind(email)
    .execute(pool)
    .await
    .expect("insert isolated test user");
    (user_id, open_id)
}

async fn seed_account(pool: &MySqlPool, owner_id: &str, suffix: &str) -> String {
    let account_id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency,is_system) VALUES (?,?,?,'checking','active','USD',FALSE)")
        .bind(&account_id)
        .bind(owner_id)
        .bind(format!("TEST-ACCOUNT-{suffix}"))
        .execute(pool)
        .await
        .expect("insert isolated test account");
    account_id
}

async fn seed_posted_transfer(
    pool: &MySqlPool,
    owner_id: &str,
    account_id: &str,
    system_account_id: &str,
    ordinal: i64,
) {
    let transaction_id = Uuid::new_v4().to_string();
    let reference = format!("STMT-{}", &Uuid::new_v4().simple().to_string()[..24]);
    let amount_minor = 1_000 * ordinal;
    let created_at = (Utc::now() - Duration::minutes(2 - ordinal)).naive_utc();
    sqlx::query("INSERT INTO journal_transactions (id,reference,kind,status,amount_minor,currency,memo,created_by_user_id,created_at) VALUES (?,?, 'internal_transfer','posted',?,'USD',?,?,?)")
        .bind(&transaction_id)
        .bind(reference)
        .bind(amount_minor)
        .bind(if ordinal == 2 { "=HYPERLINK(\"https://example.invalid\")" } else { "isolated statement row" })
        .bind(owner_id)
        .bind(created_at)
        .execute(pool)
        .await
        .expect("insert isolated journal transaction");
    for (account, side) in [(account_id, "debit"), (system_account_id, "credit")] {
        sqlx::query("INSERT INTO ledger_entries (id,journal_transaction_id,account_id,side,amount_minor) VALUES (?,?,?,?,?)")
            .bind(Uuid::new_v4().to_string())
            .bind(&transaction_id)
            .bind(account)
            .bind(side)
            .bind(amount_minor)
            .execute(pool)
            .await
            .expect("insert isolated ledger entry");
    }
}

#[tokio::test]
#[ignore = "run only inside manus-webdev-test with an empty database and isolated API server"]
async fn statement_http_is_paginated_and_owner_scoped() {
    let database_url = std::env::var("DATABASE_URL").expect("isolated DATABASE_URL");
    if std::env::var("AEGISBANK_CI_TEST_ACTIVE").as_deref() == Ok("1") {
        let parsed = url::Url::parse(&database_url).expect("valid isolated CI database URL");
        assert!(
            matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1")),
            "CI HTTP tests may only use a loopback MySQL host"
        );
        assert_eq!(
            parsed.path().trim_start_matches('/'),
            "aegisbank_ci",
            "CI HTTP tests require the dedicated aegisbank_ci database"
        );
    } else {
        assert_eq!(
            std::env::var("MANUS_WEBDEV_TEST_ACTIVE").as_deref(),
            Ok("1"),
            "HTTP fixtures must run inside manus-webdev-test",
        );
    }
    let project_id = std::env::var("MANUS_PROJECT_ID").expect("project id");
    let jwt_secret = std::env::var("MANUS_JWT_SECRET").expect("isolated JWT secret");
    let base_url = std::env::var("MANUS_WEBDEV_TEST_BASE_URL").expect("isolated server URL");
    let pool = MySqlPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .expect("connect to isolated database");

    let legacy_role: String =
        sqlx::query_scalar("SELECT role FROM users WHERE open_id='legacy-first-user'")
            .fetch_one(&pool)
            .await
            .expect("migrated legacy administrator");
    let bootstrap_flag: String = sqlx::query_scalar(
        "SELECT setting_value FROM app_settings WHERE setting_key='admin_bootstrap_available'",
    )
    .fetch_one(&pool)
    .await
    .expect("migrated bootstrap setting");
    assert_eq!(legacy_role, "customer");
    assert_eq!(bootstrap_flag, "false");

    let (owner_id, open_id) = seed_user(&pool, "Statement Owner", "owner@example.test").await;
    let (other_user_id, _) = seed_user(&pool, "Other User", "other@example.test").await;
    sqlx::query("UPDATE users SET role='admin' WHERE id=?")
        .bind(&owner_id)
        .execute(&pool)
        .await
        .expect("seed stale admin role for reconciliation test");
    let owned_account = seed_account(&pool, &owner_id, "OWNED").await;
    let other_account = seed_account(&pool, &other_user_id, "PRIVATE").await;
    let system_account_id = Uuid::new_v4().to_string();
    let system_number = format!("SYS-{}", &Uuid::new_v4().simple().to_string()[..24]);
    sqlx::query("INSERT INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency,is_system) VALUES (?,NULL,?,'system','active','USD',TRUE)")
        .bind(&system_account_id)
        .bind(system_number)
        .execute(&pool)
        .await
        .expect("insert isolated system account");
    seed_posted_transfer(&pool, &owner_id, &owned_account, &system_account_id, 1).await;
    seed_posted_transfer(&pool, &owner_id, &owned_account, &system_account_id, 2).await;

    let jti = Uuid::new_v4().to_string();
    let csrf = Uuid::new_v4().simple().to_string();
    sqlx::query("INSERT INTO user_sessions (jti,user_id,expires_at) VALUES (?,?,DATE_ADD(UTC_TIMESTAMP(6), INTERVAL 1 HOUR))")
        .bind(&jti)
        .bind(&owner_id)
        .execute(&pool)
        .await
        .expect("insert isolated session");
    let issued_at = Utc::now().timestamp() as usize;
    let token = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "appId": project_id,
            "openId": open_id,
            "iat": issued_at,
            "exp": issued_at + 3600,
            "jti": jti,
            "csrf": csrf,
            "aegisSession": true
        }),
        &EncodingKey::from_secret(jwt_secret.as_bytes()),
    )
    .expect("sign isolated application session");
    let cookie = format!("webdev_app_session={token}");
    let client = reqwest::Client::new();
    let statement_url = format!("{base_url}/api/accounts/{owned_account}/statement");

    let identity = client
        .get(format!("{base_url}/api/auth/me"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("session identity request");
    assert_eq!(identity.status(), StatusCode::OK);
    let identity: Value = identity.json().await.expect("session identity JSON");
    assert_eq!(identity["user"]["role"], "customer");
    let admin_overview = client
        .get(format!("{base_url}/api/admin/overview"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("admin access after allowlist reconciliation");
    assert_eq!(admin_overview.status(), StatusCode::FORBIDDEN);

    let first = client
        .get(&statement_url)
        .header(header::COOKIE, &cookie)
        .query(&[("limit", "1")])
        .send()
        .await
        .expect("first isolated statement request");
    assert_eq!(first.status(), StatusCode::OK);
    let page_one: Value = first.json().await.expect("first statement JSON");
    assert_eq!(page_one["transactions"].as_array().unwrap().len(), 1);
    assert_eq!(page_one["transactions"][0]["amountMinor"], 2_000);
    assert_eq!(
        page_one["transactions"][0]["memo"],
        "=HYPERLINK(\"https://example.invalid\")"
    );
    let next_cursor = page_one["nextCursor"]
        .as_str()
        .expect("first page has a continuation cursor");

    let second = client
        .get(&statement_url)
        .header(header::COOKIE, &cookie)
        .query(&[("limit", "1"), ("cursor", next_cursor)])
        .send()
        .await
        .expect("second isolated statement request");
    assert_eq!(second.status(), StatusCode::OK);
    let page_two: Value = second.json().await.expect("second statement JSON");
    assert_eq!(page_two["transactions"].as_array().unwrap().len(), 1);
    assert_eq!(page_two["transactions"][0]["amountMinor"], 1_000);
    assert!(page_two["nextCursor"].is_null());

    let private_account = client
        .get(format!("{base_url}/api/accounts/{other_account}/statement"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("other-owner statement request");
    assert_eq!(private_account.status(), StatusCode::NOT_FOUND);

    let invalid_cursor = client
        .get(&statement_url)
        .header(header::COOKIE, &cookie)
        .query(&[("cursor", "!!!")])
        .send()
        .await
        .expect("invalid cursor request");
    assert_eq!(invalid_cursor.status(), StatusCode::BAD_REQUEST);
}
