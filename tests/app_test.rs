//! The assembled service: every route inside Axa's middleware, as `start`
//! serves it. Runs against a real PostgreSQL via `DATABASE_URL`.

use axa::{AppContext, Environment, config::Config};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use master_patient_index::app::{App, defaults, setting};
use tower::ServiceExt;

async fn app() -> Router {
    let environment = Environment::Production;
    let config = Config::from_lookup(&environment, &defaults(), |name| {
        setting(name, |name| match name {
            "DB_ALLOW_INSECURE" => Some("true".to_string()),
            _ => std::env::var(name).ok(),
        })
    })
    .expect("production settings");
    let ctx: AppContext = App::context(environment, config)
        .await
        .expect("database connection");
    App::router(&ctx).expect("router")
}

async fn send(request: Request<Body>) -> axum::response::Response {
    app().await.oneshot(request).await.expect("a response")
}

async fn get(path: &str) -> axum::response::Response {
    send(Request::get(path).body(Body::empty()).unwrap()).await
}

fn csp(response: &axum::response::Response) -> &str {
    response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .expect("a content security policy")
        .to_str()
        .unwrap()
}

#[tokio::test]
async fn probes_answer() {
    for path in ["/_health/live", "/_health/ready", "/api/v1/health"] {
        assert_eq!(get(path).await.status(), StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn pages_and_their_files_are_allowed_to_load() {
    for path in [
        "/",
        "/static/css/app.css",
        "/static/htmx.min.js",
        "/swagger-ui/",
    ] {
        let response = get(path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert!(csp(&response).starts_with("default-src 'self'"), "{path}");
    }
}

#[tokio::test]
async fn the_api_keeps_the_strict_policy() {
    let response = get("/api/v1/health").await;
    assert!(csp(&response).starts_with("default-src 'none'"));
}

#[tokio::test]
async fn a_missing_static_file_is_not_found() {
    assert_eq!(
        get("/static/missing.css").await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn an_unknown_path_still_has_the_security_headers() {
    let response = get("/nowhere").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(response.headers().contains_key("x-request-id"));
    assert!(
        response
            .headers()
            .contains_key(header::X_CONTENT_TYPE_OPTIONS)
    );
}

#[tokio::test]
async fn another_site_cannot_write() {
    let request = Request::post("/patients")
        .header("sec-fetch-site", "cross-site")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("family_name=Forged"))
        .unwrap();
    assert_eq!(send(request).await.status(), StatusCode::FORBIDDEN);
}
