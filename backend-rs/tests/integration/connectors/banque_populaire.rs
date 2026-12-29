//! BanquePopulaireController over HTTP, the sidecar stubbed: what it adds to the shared BPCE
//! engine (tested with Caisse d'Epargne) is the regional bank, sent at login, stored on the
//! session and stamped on the imported accounts.

use picsou::ledger::sidecar::SidecarBank;
use picsou::testing::{Client, TestApp};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::caisse_epargne::{account, keypad, mount_keypad_and_complete, positions, tx};
use super::support::{
    admin, answer, app_with_sidecar, d, member, session_of, settle, store_session,
};

const URL: &str = "BANQUE_POPULAIRE_AUTH_URL";
const BANK: SidecarBank = SidecarBank::BanquePopulaire;
const BASE: &str = "/api/banque-populaire";

async fn mount_initiate(sidecar: &MockServer, body: Value) {
    Mock::given(method("POST"))
        .and(path("/initiate"))
        .and(body_json(body))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "processId": "p-1", "keypad": keypad(10), "expiresInSeconds": 120 }),
        ))
        .expect(1)
        .mount(sidecar)
        .await;
}

#[tokio::test]
async fn a_login_at_a_regional_bank_stores_its_region_and_the_sync_names_the_accounts_after_it() {
    let sidecar = MockServer::start().await;
    mount_initiate(
        &sidecar,
        json!({ "customerId": "A1234567", "region": "RIVES_DE_PARIS" }),
    )
    .await;
    mount_keypad_and_complete(&sidecar).await;
    answer(&sidecar, "/accounts", json!({ "accounts": [
        account("1", "CURRENT_ACCOUNT", "10", json!({ "transactions": [tx("t1", "2026-01-10", "-1", "", json!({}))] })),
        account("bp_2", "COOPERATIVE_SHARES", "20", json!({})),
    ] })).await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;

    let started = client
        .post(&format!("{BASE}/auth/initiate"))
        .json(&json!({ "customerId": "A1234567", "region": "RIVES_DE_PARIS" }))
        .send()
        .await;
    assert_eq!(started.status, 200, "{}", started.text());
    client
        .post(&format!("{BASE}/auth/keypad"))
        .json(&positions())
        .send()
        .await;
    let completed = client
        .post(&format!("{BASE}/auth/complete"))
        .json(&json!({ "processId": "p-1" }))
        .send()
        .await;
    assert_eq!(completed.json(), json!({ "connected": true }));
    let session = session_of(&app, BANK, member_id).await.expect("session");
    assert_eq!(session.region.as_deref(), Some("RIVES_DE_PARIS"));

    assert_eq!(
        client.post(&format!("{BASE}/sync")).send().await.status,
        202
    );
    settle(&app).await;
    let status: Value = client.get(&format!("{BASE}/status")).send().await.json();
    assert_eq!(status["syncStatus"], "SUCCESS", "{status}");
    assert_eq!(status["remembered"], true);
    let accounts: Vec<(String, String, String, Decimal, Option<String>)> = picsou::db::query_as(
        "SELECT external_account_id, name, provider, current_balance, logo_url FROM account ORDER BY external_account_id",
    )
    .fetch_all(&app.state.db)
    .await
    .unwrap();
    let provider = "Banque Populaire Rives de Paris".to_owned();
    assert_eq!(
        accounts,
        vec![
            (
                "bp_1".into(),
                "Banque Populaire account".into(),
                provider.clone(),
                d("10"),
                None
            ),
            (
                "bp_2".into(),
                "Parts sociales".into(),
                provider,
                d("20"),
                None
            ),
        ]
    );
    let label: String = picsou::db::query_scalar("SELECT description FROM \"transaction\"")
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(label, "Banque Populaire transaction");
}

#[tokio::test]
async fn an_empty_identifier_reuses_the_remembered_one_at_its_own_region() {
    let sidecar = MockServer::start().await;
    mount_initiate(
        &sidecar,
        json!({ "customerId": "B7654321", "region": "BRED" }),
    )
    .await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    let credentials = app
        .state
        .crypto
        .encrypt(r#"{"customerId":"B7654321"}"#)
        .unwrap();
    picsou::db::query(
        "INSERT INTO sidecar_session (bank, member_id, session_state, encrypted_credentials, region, last_validated_at, \
         is_active, sync_status) VALUES ('BANQUE_POPULAIRE', $1, 'x', $2, 'BRED', now(), true, 'IDLE')",
    )
    .bind(member_id)
    .bind(credentials)
    .execute(&app.state.db)
    .await
    .unwrap();

    let started = client
        .post(&format!("{BASE}/auth/initiate"))
        .json(&json!({ "customerId": "", "region": "NORD" }))
        .send()
        .await;
    assert_eq!(started.status, 200, "{}", started.text());
}

#[tokio::test]
async fn the_region_is_read_by_its_exact_name_before_any_attempt_is_spent() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, _) = admin(&app).await;
    for body in [
        json!({ "customerId": "A1234567", "region": "bred" }),
        json!({ "customerId": "A1234567", "region": "ATLANTIS" }),
        json!({ "customerId": "A1234567" }),
        json!({ "customerId": "A12-4567", "region": "BRED" }),
        json!({ "customerId": "", "region": 1 }),
    ] {
        let response = client
            .post(&format!("{BASE}/auth/initiate"))
            .json(&body)
            .send()
            .await;
        assert_eq!(response.status, 400, "{body}");
        assert_eq!(
            response.json()["detail"],
            "The Banque Populaire request is not valid"
        );
    }
    let status: Value = client.get(&format!("{BASE}/status")).send().await.json();
    assert_eq!(
        status,
        json!({ "isActive": false, "syncStatus": "IDLE", "unsupported": [], "remembered": false, "unsupportedCount": 0 })
    );
    assert!(
        sidecar
            .received_requests()
            .await
            .unwrap_or_default()
            .is_empty()
    );
}

#[tokio::test]
async fn daily_sync_reuses_the_approved_regional_session_until_expiry() {
    super::caisse_epargne::check_daily_bpce(
        URL,
        BASE,
        json!({"customerId":"A1234567","region":"NORD"}),
        "Banque Populaire du Nord",
    )
    .await;
}

#[tokio::test]
async fn approved_cookie_changes_survive_a_failed_import() {
    super::caisse_epargne::check_bpce_renewal(URL, BANK, ".banquepopulaire.fr").await;
}

async fn sync(sidecar: &MockServer, app: &TestApp, client: &Client, accounts: Value) -> Value {
    sidecar.reset().await;
    answer(sidecar, "/accounts", accounts).await;
    let queued = client.post(&format!("{BASE}/sync")).send().await;
    assert_eq!(queued.status, 202, "{}", queued.text());
    settle(app).await;
    client.get(&format!("{BASE}/status")).send().await.json()
}

async fn stored(app: &TestApp) -> Vec<(i64, String, Decimal)> {
    picsou::db::query_as("SELECT id, external_account_id, current_balance FROM account ORDER BY id")
        .fetch_all(&app.state.db)
        .await
        .unwrap()
}

/// The bank puts the operations of an inactive customer to sleep and numbers them again later.
#[tokio::test]
async fn an_account_read_while_its_operations_slept_is_the_same_once_they_are_back() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    store_session(&app, BANK, member_id, "plain-state").await;
    let asleep = |balance: &str| json!({ "dormant": true, "accounts": [account("contract:CPT1", "LIVRET_JEUNE", balance, json!({}))] });

    for balance in ["10", "11"] {
        let after = sync(&sidecar, &app, &client, asleep(balance)).await;
        assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    }
    let first = stored(&app).await;
    assert_eq!(first.len(), 1);
    assert_eq!(
        (first[0].1.as_str(), first[0].2),
        ("bp_contract:CPT1", d("11"))
    );

    let awake = account(
        "1001",
        "LIVRET_JEUNE",
        "12",
        json!({ "dormantId": "contract:CPT1", "transactions": [
            tx("t1", "2025-06-20", "2", "INTERETS", json!({}))
        ] }),
    );
    let after = sync(&sidecar, &app, &client, json!({ "accounts": [awake] })).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    assert_eq!(
        stored(&app).await,
        vec![(first[0].0, "bp_1001".into(), d("12"))]
    );

    let operations: Vec<(i64, Decimal)> =
        picsou::db::query_as("SELECT account_id, amount FROM transaction")
            .fetch_all(&app.state.db)
            .await
            .unwrap();
    assert_eq!(operations, vec![(first[0].0, d("2"))]);

    // Asleep again: the number is known, so nothing is imported beside it.
    let after = sync(&sidecar, &app, &client, asleep("13")).await;
    assert_eq!(after["lastSyncError"], "UPSTREAM_UNAVAILABLE", "{after}");
    assert_eq!(
        stored(&app).await,
        vec![(first[0].0, "bp_1001".into(), d("12"))]
    );
}

#[tokio::test]
async fn a_sleeping_customer_never_brings_back_an_account_the_member_deleted() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    store_session(&app, BANK, member_id, "plain-state").await;
    let book = |id: &str| json!({ "accounts": [account(id, "LIVRET_JEUNE", "10", json!({}))] });
    sync(&sidecar, &app, &client, book("1001")).await;
    let id = stored(&app).await[0].0;
    let gone = client.delete(&format!("/api/accounts/{id}")).send().await;
    assert!(gone.status.is_success(), "{}", gone.text());

    let mut asleep = book("contract:CPT1");
    asleep["dormant"] = json!(true);
    let after = sync(&sidecar, &app, &client, asleep.clone()).await;
    assert_eq!(after["lastSyncError"], "UPSTREAM_UNAVAILABLE", "{after}");
    assert_eq!(stored(&app).await, vec![(id, "bp_1001".into(), d("10"))]);

    // Another member who never imported anything is not held back by it.
    let (other, other_id) = member(&app, "bob").await;
    store_session(&app, BANK, other_id, "plain-state").await;
    let after = sync(&sidecar, &app, &other, asleep).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    let theirs = stored(&app).await[1].clone();
    assert_eq!(theirs.1, "bp_contract:CPT1");

    // Nor renamed by a number the first one gets.
    let mut awake = book("1002");
    awake["accounts"][0]["dormantId"] = json!("contract:CPT1");
    let after = sync(&sidecar, &app, &client, awake).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    assert!(stored(&app).await.contains(&theirs));
}

#[tokio::test]
async fn an_account_deleted_while_its_operations_slept_stays_deleted_once_they_are_back() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    store_session(&app, BANK, member_id, "plain-state").await;
    let asleep = json!({ "dormant": true, "accounts": [account("contract:CPT1", "LIVRET_JEUNE", "10", json!({}))] });
    sync(&sidecar, &app, &client, asleep).await;
    let id = stored(&app).await[0].0;
    let gone = client.delete(&format!("/api/accounts/{id}")).send().await;
    assert!(gone.status.is_success(), "{}", gone.text());

    let back = json!({ "dormantId": "contract:CPT1" });
    let awake = json!({ "accounts": [account("1001", "LIVRET_JEUNE", "12", back)] });
    let after = sync(&sidecar, &app, &client, awake).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    assert_eq!(stored(&app).await, vec![(id, "bp_1001".into(), d("10"))]);
    let listed = client.get("/api/accounts").send().await.json();
    assert_eq!(listed, json!([]));
}

#[tokio::test]
async fn a_loan_keeps_the_debited_account_its_member_chose_while_operations_sleep() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    store_session(&app, BANK, member_id, "plain-state").await;
    let asleep = json!({ "dormant": true, "accounts": [
        account("contract:CPT1", "CURRENT_ACCOUNT", "100", json!({})),
        account("contract:CPT2", "LOAN", "-9400", json!({ "loan": {
            "borrowedAmount": "10000", "interestRate": "0.03", "monthlyPayment": "300",
            "firstDueDate": "2025-11-05", "lastDueDate": "2028-10-05",
            "linkedIban": "FR7612345000000000000000001"
        } })),
    ] });
    let linked = async || -> Option<i64> {
        picsou::db::query_scalar("SELECT linked_account_id FROM debt")
            .fetch_one(&app.state.db)
            .await
            .unwrap()
    };
    sync(&sidecar, &app, &client, asleep.clone()).await;
    assert_eq!(linked().await, None);

    let current = stored(&app).await[0].0;
    picsou::db::query("UPDATE debt SET linked_account_id = $1")
        .bind(current)
        .execute(&app.state.db)
        .await
        .unwrap();
    let after = sync(&sidecar, &app, &client, asleep).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
    assert_eq!(linked().await, Some(current));
}

#[tokio::test]
async fn an_unusable_dormant_id_is_ignored() {
    let sidecar = MockServer::start().await;
    let app = app_with_sidecar(URL, &sidecar).await;
    let (client, member_id) = admin(&app).await;
    store_session(&app, BANK, member_id, "plain-state").await;
    let odd = json!({ "dormantId": "x".repeat(200) });
    let awake = json!({ "accounts": [account("1001", "LIVRET_JEUNE", "10", odd)] });
    let after = sync(&sidecar, &app, &client, awake).await;
    assert_eq!(after["syncStatus"], "SUCCESS", "{after}");
}
