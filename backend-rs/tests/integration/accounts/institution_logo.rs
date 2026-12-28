//! InstitutionLogoControllerTest and InstitutionLogoServiceTest over HTTP, the icon service
//! stubbed with wiremock.

use std::time::Duration;

use picsou::testing::{Client, TestApp};
use reqwest::StatusCode;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::support::share;

const PASSWORD: &str = "member-pass-1234";
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, 1, 2];

async fn bank_account(app: &TestApp, member_id: i64, domain: Option<&str>) -> i64 {
    picsou::db::query_scalar(
        "INSERT INTO account (member_id, name, type, currency, current_balance, is_manual, color, institution_domain, created_at, updated_at) \
         VALUES ($1, 'Chase', 'CHECKING'::account_type, 'USD', 0, false, '#000000', $2, now(), now()) RETURNING id",
    )
    .bind(member_id)
    .bind(domain)
    .fetch_one(&app.state.db)
    .await
    .expect("account")
}

async fn enable_logos(app: &TestApp, member_id: i64) {
    picsou::db::query(
        "INSERT INTO budget_settings (member_id, logo_fetch_enabled) VALUES ($1, true)",
    )
    .bind(member_id)
    .execute(&app.state.db)
    .await
    .expect("budget settings");
}

async fn icon(server: &MockServer, domain: &str, body: &[u8], content_type: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/ip3/{domain}.ico")))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body.to_vec(), content_type))
        .mount(server)
        .await;
}

async fn hits(server: &MockServer) -> usize {
    server.received_requests().await.unwrap_or_default().len()
}

/// An app whose icon service is the stub, and Bob signed in with logos on.
async fn setup() -> (MockServer, TestApp, i64, Client) {
    let server = MockServer::start().await;
    let app = TestApp::builder()
        .env("DUCKDUCKGO_ICONS_URL", server.uri())
        .with_admin()
        .spawn()
        .await;
    let (_, member) = app.create_member("bob", PASSWORD).await;
    enable_logos(&app, member).await;
    let client = app.login("bob", PASSWORD).await;
    (server, app, member, client)
}

fn logo_path(id: i64) -> String {
    format!("/api/accounts/{id}/institution-logo")
}

#[tokio::test]
async fn serves_the_image_with_the_type_its_bytes_have_a_sandbox_policy_and_private_caching() {
    let (server, app, member, client) = setup().await;
    icon(&server, "chase.com", PNG, "text/html").await;
    let id = bank_account(&app, member, Some("chase.com")).await;

    let response = client.get(&logo_path(id)).send().await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, PNG);
    assert_eq!(response.header("content-type"), Some("image/png"));
    assert_eq!(
        response.header("content-security-policy"),
        Some("default-src 'none'; sandbox")
    );
    assert_eq!(
        response.header("cache-control"),
        Some("max-age=86400, private")
    );
    assert_eq!(response.header("pragma"), None);
}

#[tokio::test]
async fn logos_off_look_like_a_missing_logo_and_fetch_nothing() {
    let server = MockServer::start().await;
    let app = TestApp::builder()
        .env("DUCKDUCKGO_ICONS_URL", server.uri())
        .with_admin()
        .spawn()
        .await;
    let (_, member) = app.create_member("bob", PASSWORD).await;
    let id = bank_account(&app, member, Some("chase.com")).await;
    let client = app.login("bob", PASSWORD).await;

    let response = client.get(&logo_path(id)).send().await;
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    assert!(response.body.is_empty());
    assert_eq!(hits(&server).await, 0);
}

#[tokio::test]
async fn another_members_account_or_one_without_a_domain_has_no_logo_and_fetches_nothing() {
    let (server, app, member, client) = setup().await;
    let (_, carol) = app.create_member("carol", PASSWORD).await;
    let hers = bank_account(&app, carol, Some("chase.com")).await;
    let bare = bank_account(&app, member, None).await;
    let blank = bank_account(&app, member, Some("  ")).await;

    for id in [hers, bare, blank] {
        assert_eq!(
            client.get(&logo_path(id)).send().await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(hits(&server).await, 0);
}

#[tokio::test]
async fn two_accounts_of_one_bank_cost_one_fetch_until_the_day_has_passed() {
    let (server, app, member, client) = setup().await;
    icon(&server, "chase.com", PNG, "image/png").await;
    let first = bank_account(&app, member, Some("chase.com")).await;
    let second = bank_account(&app, member, Some("chase.com")).await;

    assert_eq!(
        client.get(&logo_path(first)).send().await.status,
        StatusCode::OK
    );
    assert_eq!(
        client.get(&logo_path(second)).send().await.status,
        StatusCode::OK
    );
    assert_eq!(hits(&server).await, 1);
    // The session expires long before the cache does: sign in again after each jump.
    app.clock.advance(Duration::from_secs(23 * 3600));
    let client = app.login("bob", PASSWORD).await;
    assert_eq!(
        client.get(&logo_path(first)).send().await.status,
        StatusCode::OK
    );
    assert_eq!(hits(&server).await, 1);
    app.clock.advance(Duration::from_secs(2 * 3600));
    let client = app.login("bob", PASSWORD).await;
    assert_eq!(
        client.get(&logo_path(first)).send().await.status,
        StatusCode::OK
    );
    assert_eq!(hits(&server).await, 2);
}

#[tokio::test]
async fn svg_html_and_oversized_icons_are_refused_and_remembered_as_misses_for_an_hour() {
    let (server, app, member, client) = setup().await;
    icon(
        &server,
        "svg.example",
        b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>",
        "image/png",
    )
    .await;
    icon(
        &server,
        "html.example",
        b"<!doctype html><script>alert(1)</script>",
        "image/x-icon",
    )
    .await;
    let mut big = vec![0u8; 128 * 1024 + 1];
    big[..PNG.len()].copy_from_slice(PNG);
    icon(&server, "big.example", &big, "image/png").await;
    let ids = [
        bank_account(&app, member, Some("svg.example")).await,
        bank_account(&app, member, Some("html.example")).await,
        bank_account(&app, member, Some("big.example")).await,
        bank_account(&app, member, Some("missing.example")).await,
    ];

    for id in ids {
        assert_eq!(
            client.get(&logo_path(id)).send().await.status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            client.get(&logo_path(id)).send().await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(hits(&server).await, 4, "each miss is fetched once");
    app.clock.advance(Duration::from_secs(61 * 60));
    let client = app.login("bob", PASSWORD).await;
    assert_eq!(
        client.get(&logo_path(ids[0])).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(hits(&server).await, 5, "a miss is retried after an hour");
}

#[tokio::test]
async fn the_per_ip_bucket_refuses_the_sixty_first_request_of_a_minute() {
    let (_server, app, member, client) = setup().await;
    let bare = bank_account(&app, member, None).await;

    for _ in 0..60 {
        assert_eq!(
            client.get(&logo_path(bare)).send().await.status,
            StatusCode::NOT_FOUND
        );
    }
    let refused = client.get(&logo_path(bare)).send().await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.body.is_empty());
}

async fn provided_account(app: &TestApp, member_id: i64, provider: &str) -> i64 {
    let id = bank_account(app, member_id, None).await;
    picsou::db::query("UPDATE account SET provider = $2 WHERE id = $1")
        .bind(id)
        .bind(provider)
        .execute(&app.state.db)
        .await
        .expect("provider");
    id
}

/// `hasProviderIcon` as the member reads it on the account: null when it is absent.
async fn has_provider_icon(client: &Client, id: i64) -> serde_json::Value {
    let response = client.get(&format!("/api/accounts/{id}")).send().await;
    response.json()["hasProviderIcon"].clone()
}

#[tokio::test]
async fn a_provider_without_a_logo_takes_the_icon_of_its_site() {
    let (server, app, member, client) = setup().await;
    icon(&server, "www.caisse-epargne.fr", PNG, "image/png").await;
    let id = provided_account(&app, member, "Caisse d'Epargne").await;

    assert_eq!(has_provider_icon(&client, id).await, true);
    let response = client.get(&logo_path(id)).send().await;
    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(response.body, PNG);
}

#[tokio::test]
async fn an_unknown_provider_has_no_icon_and_fetches_nothing() {
    let (server, app, member, client) = setup().await;
    // A label is never turned into a host: only a listed provider is asked for.
    let id = provided_account(&app, member, "www.example.com").await;

    assert!(has_provider_icon(&client, id).await.is_null());
    assert_eq!(
        client.get(&logo_path(id)).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(hits(&server).await, 0);
}

#[tokio::test]
async fn a_member_an_account_is_shared_with_is_offered_no_icon() {
    let (server, app, member, _client) = setup().await;
    let (_, carol) = app.create_member("carol", PASSWORD).await;
    enable_logos(&app, carol).await;
    let id = provided_account(&app, member, "Caisse d'Epargne").await;
    share(&app, id, carol, "50.000").await;
    let carol = app.login("carol", PASSWORD).await;

    // The logo route answers the owner only, so the account must not promise one.
    assert!(has_provider_icon(&carol, id).await.is_null());
    let list = carol.get("/api/accounts").send().await.json();
    assert_eq!(list[0]["id"], id);
    assert!(list[0]["hasProviderIcon"].is_null());
    assert_eq!(
        carol.get(&logo_path(id)).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(hits(&server).await, 0);
}

#[tokio::test]
async fn the_bank_behind_a_bridge_comes_before_the_site_of_the_provider() {
    let (server, app, member, client) = setup().await;
    icon(&server, "chase.com", PNG, "image/png").await;
    let id = bank_account(&app, member, Some("chase.com")).await;
    picsou::db::query("UPDATE account SET provider = 'PayPal' WHERE id = $1")
        .bind(id)
        .execute(&app.state.db)
        .await
        .expect("provider");

    assert_eq!(
        client.get(&logo_path(id)).send().await.status,
        StatusCode::OK
    );
    let asked = server.received_requests().await.unwrap_or_default();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].url.path(), "/ip3/chase.com.ico");
}
