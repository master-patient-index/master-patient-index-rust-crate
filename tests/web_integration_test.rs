//! Integration tests for the HTML web UI.
//!
//! Runs against a real PostgreSQL via `DATABASE_URL` — see
//! `podman-compose.test.yml`. Tests exercise route → handler → repository →
//! template render and assert on rendered HTML, status codes, and redirects.

mod common;

use axum::{
    body::Body,
    http::{HeaderValue, Request, StatusCode, header},
};
use tower::ServiceExt;

async fn body_string(response: axum::response::Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    String::from_utf8(bytes.to_vec()).expect("utf8 body")
}

#[tokio::test]
async fn home_renders() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE),
        Some(&HeaderValue::from_static("text/html; charset=utf-8"))
    );
    let body = body_string(response).await;
    assert!(body.contains("Master Patient Index"));
    assert!(body.contains("class=\"navigation-menu\""));
}

#[tokio::test]
async fn patients_index_renders() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/patients")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    assert!(body.contains("class=\"data-table\""));
    assert!(body.contains("Family"));
    assert!(body.contains("Given"));
}

#[tokio::test]
async fn patients_new_form_renders() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/patients/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    assert!(body.contains("Register new patient"));
    assert!(body.contains("name=\"family\""));
    assert!(body.contains("name=\"given\""));
    assert!(body.contains("class=\"text-input\""));
}

#[tokio::test]
async fn patients_show_not_found() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/patients/00000000-0000-0000-0000-000000000000")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_string(response).await;
    assert!(body.contains("Patient not found"));
}

#[tokio::test]
async fn patients_create_then_show() {
    let app = common::create_test_web_router().await;
    let family = common::unique_patient_name("WebCreate");
    let form = format!(
        "family={}&given=Jane&birth_date=1985-04-12&gender=female&tax_id=&email=",
        urlencode(&family)
    );

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/patients")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();

    // Successful create redirects to /patients/{id}
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let location = response
        .headers()
        .get(header::LOCATION)
        .expect("redirect Location header")
        .to_str()
        .unwrap()
        .to_string();
    assert!(location.starts_with("/patients/"));

    // Following the redirect renders the detail page with the family name
    let show = app
        .oneshot(
            Request::builder()
                .uri(&location)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show.status(), StatusCode::OK);
    let body = body_string(show).await;
    assert!(body.contains(&family));
    assert!(body.contains("Demographics"));
}

#[tokio::test]
async fn patients_search_htmx_fragment() {
    // Seed a patient so search has something to find
    let state = common::create_test_app_state().await;
    let patient = common::create_test_patient(&state, "WebSearch").await;
    let _ = state.search_engine.index_patient(&patient);

    let app = common::create_test_web_router().await;
    let q = patient.name.family.clone();
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/patients/search?q={}", urlencode(&q)))
                .header("HX-Request", "true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    // Fragment, not full page: no <html> and no nav bar.
    assert!(!body.contains("<html"));
    assert!(!body.contains("navigation-menu"));
    // But it should be table rows.
    assert!(body.contains("<tr"));
}

#[tokio::test]
async fn patients_edit_form_renders() {
    let state = common::create_test_app_state().await;
    let patient = common::create_test_patient(&state, "WebEdit").await;

    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri(format!("/patients/{}/edit", patient.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    assert!(body.contains("Edit patient"));
    // Form prefilled with the patient's family name
    assert!(body.contains(&format!("value=\"{}\"", patient.name.family)));
}

#[tokio::test]
async fn patients_update_redirects() {
    let state = common::create_test_app_state().await;
    let patient = common::create_test_patient(&state, "WebUpdate").await;

    let app = common::create_test_web_router().await;
    let new_family = common::unique_patient_name("WebUpdated");
    let form = format!(
        "family={}&given=Web+Test&birth_date=&gender=female&tax_id=",
        urlencode(&new_family)
    );
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/patients/{}/edit", patient.id))
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let location = response
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(location, format!("/patients/{}", patient.id));

    let show = app
        .oneshot(
            Request::builder()
                .uri(location)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_string(show).await;
    assert!(body.contains(&new_family));
}

#[tokio::test]
async fn patients_delete_confirm_then_delete() {
    let state = common::create_test_app_state().await;
    let patient = common::create_test_patient(&state, "WebDelete").await;

    let app = common::create_test_web_router().await;

    let confirm = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/patients/{}/delete", patient.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(confirm.status(), StatusCode::OK);
    let confirm_body = body_string(confirm).await;
    assert!(confirm_body.contains("Delete patient"));
    assert!(confirm_body.contains("Confirm delete"));

    let delete = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/patients/{}/delete", patient.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        delete
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
        "/patients"
    );

    // After soft-delete the detail page should return 404
    let show = app
        .oneshot(
            Request::builder()
                .uri(format!("/patients/{}", patient.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn match_form_renders() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/patients/match")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    assert!(body.contains("Find a match"));
    assert!(body.contains("name=\"family\""));
    assert!(body.contains("name=\"threshold\""));
}

#[tokio::test]
async fn merge_form_renders() {
    let app = common::create_test_web_router().await;
    let response = app
        .oneshot(
            Request::builder()
                .uri("/patients/merge")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_string(response).await;
    assert!(body.contains("Merge duplicate patients"));
    assert!(body.contains("name=\"master_patient_id\""));
    assert!(body.contains("name=\"duplicate_patient_id\""));
}

#[tokio::test]
async fn merge_invalid_uuid_returns_400() {
    let app = common::create_test_web_router().await;
    let form =
        "master_patient_id=not-a-uuid&duplicate_patient_id=also-bad&merge_reason=test".to_string();
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/patients/merge")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_string(response).await;
    assert!(body.contains("Invalid UUID"));
}

/// Minimal urlencode for form values used in the tests above. Only handles the
/// characters that appear in test data (letters, digits, underscore, hyphen,
/// space → +). Keeps test deps unchanged.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            ' ' => out.push('+'),
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(c),
            other => {
                let mut buf = [0u8; 4];
                for byte in other.encode_utf8(&mut buf).as_bytes() {
                    out.push_str(&format!("%{:02X}", byte));
                }
            }
        }
    }
    out
}
