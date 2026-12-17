use chrono::{Duration, Utc};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use reqwest::{header, Client, Response, StatusCode};
use serde_json::{json, Value};
use sqlx::{mysql::MySqlPoolOptions, MySqlPool, Row};
use uuid::Uuid;

async fn seed_user(pool: &MySqlPool, label: &str) -> (String, String) {
    let id = Uuid::new_v4().to_string();
    let open_id = format!("transfer-test-{}", Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO users (id,open_id,display_name,email,role) VALUES (?,?,?,?,'customer')",
    )
    .bind(&id)
    .bind(&open_id)
    .bind(label)
    .bind(format!("{}@example.test", Uuid::new_v4().simple()))
    .execute(pool)
    .await
    .expect("insert isolated transfer test user");
    (id, open_id)
}

async fn seed_account(pool: &MySqlPool, owner_id: &str, prefix: &str) -> (String, String) {
    let id = Uuid::new_v4().to_string();
    let number = format!(
        "{prefix}{}",
        Uuid::new_v4().simple().to_string()[..20].to_uppercase()
    );
    sqlx::query(
        "INSERT INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency,is_system) VALUES (?,?,?,'checking','active','USD',FALSE)",
    )
    .bind(&id)
    .bind(owner_id)
    .bind(&number)
    .execute(pool)
    .await
    .expect("insert isolated transfer test account");
    (id, number)
}

async fn seed_opening_balance(pool: &MySqlPool, owner_id: &str, source_id: &str) -> String {
    let system_id = Uuid::new_v4().to_string();
    let system_number = format!("SYS{}", &Uuid::new_v4().simple().to_string()[..20]);
    sqlx::query(
        "INSERT INTO ledger_accounts (id,owner_user_id,account_number,account_type,status,currency,is_system) VALUES (?,NULL,?,'system','active','USD',TRUE)",
    )
    .bind(&system_id)
    .bind(system_number)
    .execute(pool)
    .await
    .expect("insert isolated system account");

    let journal_id = Uuid::new_v4().to_string();
    let reference = format!("SYN-{}", &Uuid::new_v4().simple().to_string()[..20]);
    sqlx::query(
        "INSERT INTO journal_transactions (id,reference,kind,status,amount_minor,currency,memo,created_by_user_id) VALUES (?,?,'opening_funding','posted',10000,'USD','test-only opening balance',?)",
    )
    .bind(&journal_id)
    .bind(reference)
    .bind(owner_id)
    .execute(pool)
    .await
    .expect("insert isolated opening journal");

    for (account_id, side) in [(system_id.as_str(), "debit"), (source_id, "credit")] {
        sqlx::query(
            "INSERT INTO ledger_entries (id,journal_transaction_id,account_id,side,amount_minor) VALUES (?,?,?,?,10000)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&journal_id)
        .bind(account_id)
        .bind(side)
        .execute(pool)
        .await
        .expect("insert isolated opening ledger entry");
    }
    system_id
}

async fn create_session(
    pool: &MySqlPool,
    owner_id: &str,
    open_id: &str,
    project_id: &str,
    jwt_secret: &str,
) -> (String, String) {
    let jti = Uuid::new_v4().to_string();
    let csrf = Uuid::new_v4().simple().to_string();
    let now = Utc::now();
    sqlx::query("INSERT INTO user_sessions (jti,user_id,expires_at) VALUES (?,?,?)")
        .bind(&jti)
        .bind(owner_id)
        .bind((now + Duration::hours(1)).naive_utc())
        .execute(pool)
        .await
        .expect("insert isolated session");

    let token = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "appId": project_id,
            "openId": open_id,
            "iat": now.timestamp() as usize,
            "exp": (now + Duration::hours(1)).timestamp() as usize,
            "jti": jti,
            "csrf": csrf,
            "aegisSession": true
        }),
        &EncodingKey::from_secret(jwt_secret.as_bytes()),
    )
    .expect("sign isolated test session");
    (format!("webdev_app_session={token}"), csrf)
}

async fn post_transfer(
    client: &Client,
    base_url: &str,
    cookie: &str,
    csrf: &str,
    source_id: &str,
    recipient_number: &str,
    idempotency_key: &str,
    amount_minor: i64,
) -> Response {
    client
        .post(format!("{base_url}/api/transfers"))
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, base_url)
        .header("x-csrf-token", csrf)
        .json(&json!({
            "sourceAccountId": source_id,
            "recipientAccountNumber": recipient_number,
            "amountMinor": amount_minor,
            "memo": "isolated concurrency test",
            "idempotencyKey": idempotency_key
        }))
        .send()
        .await
        .expect("send isolated transfer request")
}

async fn account_balance(pool: &MySqlPool, account_id: &str) -> i64 {
    sqlx::query(
        "SELECT CAST(COALESCE(SUM(CASE WHEN e.side='credit' THEN e.amount_minor ELSE -e.amount_minor END),0) AS SIGNED) AS balance FROM ledger_entries e JOIN journal_transactions j ON j.id=e.journal_transaction_id WHERE e.account_id=? AND j.status='posted'",
    )
    .bind(account_id)
    .fetch_one(pool)
    .await
    .expect("read isolated account balance")
    .try_get("balance")
    .expect("decode isolated account balance")
}

#[tokio::test]
#[ignore = "run only inside manus-webdev-test with a fresh isolated database and API server"]
async fn concurrent_transfers_cannot_overspend_and_idempotent_retries_do_not_duplicate() {
    let database_url = std::env::var("DATABASE_URL").expect("isolated DATABASE_URL");
    if std::env::var("AEGISBANK_CI_TEST_ACTIVE").as_deref() == Ok("1") {
        let parsed = url::Url::parse(&database_url).expect("valid isolated CI database URL");
        assert!(
            matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1")),
            "CI transfer tests may only use a loopback MySQL host"
        );
        assert_eq!(
            parsed.path().trim_start_matches('/'),
            "aegisbank_ci",
            "CI transfer tests require the dedicated aegisbank_ci database"
        );
    } else {
        assert_eq!(
            std::env::var("MANUS_WEBDEV_TEST_ACTIVE").as_deref(),
            Ok("1"),
            "transfer concurrency tests must run inside manus-webdev-test"
        );
    }
    let project_id = std::env::var("MANUS_PROJECT_ID").expect("test project id");
    let jwt_secret = std::env::var("MANUS_JWT_SECRET").expect("isolated test JWT secret");
    let base_url = std::env::var("MANUS_WEBDEV_TEST_BASE_URL")
        .expect("isolated API base URL")
        .trim_end_matches('/')
        .to_string();
    let pool = MySqlPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("connect to isolated database");

    let (owner_id, open_id) = seed_user(&pool, "Transfer Source").await;
    let (recipient_owner_id, _) = seed_user(&pool, "Transfer Recipient").await;
    let (source_id, _) = seed_account(&pool, &owner_id, "SRC").await;
    let (_, recipient_number) = seed_account(&pool, &recipient_owner_id, "RCP").await;
    let _system_id = seed_opening_balance(&pool, &owner_id, &source_id).await;
    let (cookie, csrf) = create_session(&pool, &owner_id, &open_id, &project_id, &jwt_secret).await;

    let client = Client::new();
    let key_a = Uuid::new_v4().to_string();
    let key_b = Uuid::new_v4().to_string();
    let (response_a, response_b) = tokio::join!(
        post_transfer(
            &client,
            &base_url,
            &cookie,
            &csrf,
            &source_id,
            &recipient_number,
            &key_a,
            7000
        ),
        post_transfer(
            &client,
            &base_url,
            &cookie,
            &csrf,
            &source_id,
            &recipient_number,
            &key_b,
            7000
        )
    );

    let status_a = response_a.status();
    let status_b = response_b.status();
    assert!(
        (status_a == StatusCode::OK && status_b == StatusCode::CONFLICT)
            || (status_b == StatusCode::OK && status_a == StatusCode::CONFLICT),
        "exactly one concurrent transfer should post; got {status_a} and {status_b}"
    );
    let (winner_response, winner_key) = if status_a == StatusCode::OK {
        (response_a, key_a)
    } else {
        (response_b, key_b)
    };
    let posted: Value = winner_response
        .json()
        .await
        .expect("decode successful transfer response");
    let reference = posted["transfer"]["reference"]
        .as_str()
        .expect("posted transfer reference")
        .to_string();

    let replay = post_transfer(
        &client,
        &base_url,
        &cookie,
        &csrf,
        &source_id,
        &recipient_number,
        &winner_key,
        7000,
    )
    .await;
    assert_eq!(replay.status(), StatusCode::OK);
    let replay: Value = replay.json().await.expect("decode idempotent replay");
    assert_eq!(replay["transfer"]["reference"], reference);
    assert_eq!(replay["transfer"]["idempotentReplay"], true);

    let changed_payload = post_transfer(
        &client,
        &base_url,
        &cookie,
        &csrf,
        &source_id,
        &recipient_number,
        &winner_key,
        6000,
    )
    .await;
    assert_eq!(
        changed_payload.status(),
        StatusCode::CONFLICT,
        "reusing a key with a different amount must be rejected"
    );

    let posted_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM journal_transactions WHERE created_by_user_id=? AND kind='internal_transfer' AND status='posted'",
    )
    .bind(&owner_id)
    .fetch_one(&pool)
    .await
    .expect("count posted isolated transfers");
    assert_eq!(posted_count, 1, "only one journal may be posted");

    assert_eq!(account_balance(&pool, &source_id).await, 3000);
    let recipient_id: String =
        sqlx::query_scalar("SELECT id FROM ledger_accounts WHERE account_number=?")
            .bind(&recipient_number)
            .fetch_one(&pool)
            .await
            .expect("find recipient account");
    assert_eq!(account_balance(&pool, &recipient_id).await, 7000);

    pool.close().await;
}
