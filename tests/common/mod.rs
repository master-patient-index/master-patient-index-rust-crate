//! Common test utilities for integration tests

#![allow(dead_code)] // helpers are shared across multiple test binaries

use std::sync::Arc;

use axum::Router;
use loco_rs::controller::views::engines::TeraView;
use master_patient_index::{
    api::rest::{AppState, create_router},
    config::Config,
    db::create_connection,
    matching::ProbabilisticMatcher,
    models::{Gender, HumanName, NameUse, Patient},
    search::SearchEngine,
    web::{self, WebState},
};

/// Create a test application state for integration tests
pub async fn create_test_app_state() -> AppState {
    // Load test configuration
    let config = Config::from_env().expect("Failed to load test config");

    // Create database connection
    let db = create_connection(&config.database)
        .await
        .expect("Failed to create database connection");

    // Create search engine
    let search_engine =
        SearchEngine::new(&config.search.index_path).expect("Failed to create search engine");

    // Create matcher
    let matcher = ProbabilisticMatcher::new(config.matching.clone());

    // Create application state
    AppState::new(db, search_engine, matcher, config)
}

/// Create a test router with test application state
pub async fn create_test_router() -> Router {
    let state = create_test_app_state().await;
    create_router(state)
}

/// A request body for a new patient, with every field the API requires.
pub fn patient_json(
    family: &str,
    given: &[&str],
    birth_date: &str,
    gender: &str,
) -> serde_json::Value {
    serde_json::json!({
        "id": "00000000-0000-0000-0000-000000000000",
        "identifiers": [],
        "active": true,
        "name": {
            "use_type": "official",
            "family": family,
            "given": given,
            "prefix": [],
            "suffix": []
        },
        "additional_names": [],
        "telecom": [],
        "gender": gender,
        "birth_date": birth_date,
        "deceased": false,
        "addresses": [],
        "photo": [],
        "links": [],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z"
    })
}

/// Create a test router for the HTML web UI.
///
/// Builds a `WebState` from the same `AppState` used by the JSON API tests and
/// loads Tera templates from `assets/views`. Tests run with the workspace as
/// the working directory, so the relative path resolves correctly.
pub async fn create_test_web_router() -> Router {
    let state = create_test_app_state().await;
    let views = TeraView::from_custom_dir(&"assets/views", |_| Ok(()))
        .expect("Tera view init from assets/views");
    let web_state = WebState {
        patient_repository: state.patient_repository.clone(),
        search_engine: state.search_engine.clone(),
        matcher: state.matcher.clone(),
        views: Arc::new(views),
    };
    web::router(web_state)
}

/// Create a unique test patient name to avoid conflicts
pub fn unique_patient_name(suffix: &str) -> String {
    use chrono::Utc;
    let timestamp = Utc::now().timestamp_micros();
    format!("TestPatient{}_{}", suffix, timestamp)
}

/// Persist a patient via the repository so tests can hit pages like
/// `/patients/{id}` or `/patients/{id}/edit`.
pub async fn create_test_patient(state: &AppState, family_suffix: &str) -> Patient {
    let family = unique_patient_name(family_suffix);
    let patient = Patient::new(
        HumanName {
            use_type: Some(NameUse::Official),
            family,
            given: vec!["Web".to_string(), "Test".to_string()],
            prefix: vec![],
            suffix: vec![],
        },
        Gender::Female,
    );
    state
        .patient_repository
        .create(&patient)
        .await
        .expect("create test patient")
}
