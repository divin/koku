//! Integration tests that exercise the HTTP API end to end against an
//! in-memory database with a fake clock.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use koku::api::{self, AppState};

/// A fake clock that the tests can move forward.
#[derive(Clone)]
struct FakeClock {
    seconds: Arc<AtomicI64>,
    /// Absolute unix timestamp of "local midnight", used as the day
    /// boundary. Default 0, i.e. everything happened today.
    day_start: Arc<AtomicI64>,
}

impl FakeClock {
    fn at(seconds: i64) -> FakeClock {
        FakeClock {
            seconds: Arc::new(AtomicI64::new(seconds)),
            day_start: Arc::new(AtomicI64::new(0)),
        }
    }

    fn set_day_start(&self, absolute: i64) {
        self.day_start.store(absolute, Ordering::SeqCst);
    }
}

fn test_app(clock: FakeClock) -> Router {
    let now_clock = clock.clone();
    let day_clock = clock.clone();
    let state = AppState::for_tests(
        Arc::new(move || now_clock.seconds.load(Ordering::SeqCst)),
        Arc::new(move |_now: i64| day_clock.day_start.load(Ordering::SeqCst)),
    );
    // The static dir is irrelevant for API tests.
    api::router(state, std::path::PathBuf::from("does-not-exist"))
}

async fn request(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(value) => builder
            .header("content-type", "application/json")
            .body(Body::from(value.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

async fn create_activity(router: &Router, name: &str) -> Value {
    let (status, body) = request(
        router,
        Method::POST,
        "/api/activities",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create failed: {body}");
    body
}

#[tokio::test]
async fn creating_and_listing_activities() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock);
    let created = create_activity(&router, "Japanese Study").await;
    assert_eq!(created["name"], "Japanese Study");
    assert_eq!(created["total_seconds"], 0);
    assert_eq!(created["running_since"], Value::Null);

    let (_, list) = request(&router, Method::GET, "/api/activities", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn creating_an_activity_with_a_blank_name_fails() {
    let router = test_app(FakeClock::at(1_000));
    for name in ["", "   "] {
        let (status, body) = request(
            &router,
            Method::POST,
            "/api/activities",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "blank name {name:?}: {body}"
        );
    }
}

#[tokio::test]
async fn names_are_trimmed_on_create() {
    let router = test_app(FakeClock::at(1_000));
    let created = create_activity(&router, "  Japanese Study  ").await;
    assert_eq!(created["name"], "Japanese Study");
}

#[tokio::test]
async fn renaming_an_activity() {
    let router = test_app(FakeClock::at(1_000));
    let created = create_activity(&router, "Old Name").await;
    let id = created["id"].as_i64().unwrap();

    let (status, body) = request(
        &router,
        Method::PATCH,
        &format!("/api/activities/{id}"),
        Some(json!({ "name": "New Name" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "New Name");
}

#[tokio::test]
async fn renaming_a_missing_activity_returns_404() {
    let router = test_app(FakeClock::at(1_000));
    let (status, _) = request(
        &router,
        Method::PATCH,
        "/api/activities/999",
        Some(json!({ "name": "New Name" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn deleting_an_activity() {
    let router = test_app(FakeClock::at(1_000));
    let created = create_activity(&router, "Doomed").await;
    let id = created["id"].as_i64().unwrap();

    let (status, _) = request(
        &router,
        Method::DELETE,
        &format!("/api/activities/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, list) = request(&router, Method::GET, "/api/activities", None).await;
    assert!(list.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn deleting_a_missing_activity_returns_404() {
    let router = test_app(FakeClock::at(1_000));
    let (status, _) = request(&router, Method::DELETE, "/api/activities/999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn start_then_pause_records_the_session() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "Rust Practice").await;
    let id = created["id"].as_i64().unwrap();

    clock.seconds.store(2_000, Ordering::SeqCst);
    let (status, after_start) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_start["running_since"], 2_000);

    clock.seconds.store(2_500, Ordering::SeqCst);
    let (status, after_pause) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_pause["running_since"], Value::Null);
    assert_eq!(after_pause["total_seconds"], 500);
    assert_eq!(after_pause["today_seconds"], 500);
}

#[tokio::test]
async fn starting_twice_is_idempotent() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    clock.seconds.store(2_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(3_000, Ordering::SeqCst);
    let (_, second) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    assert_eq!(
        second["running_since"], 2_000,
        "second start must be a no-op"
    );
}

#[tokio::test]
async fn starting_a_second_activity_pauses_the_first() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let a = create_activity(&router, "A").await;
    let b = create_activity(&router, "B").await;
    let (id_a, id_b) = (a["id"].as_i64().unwrap(), b["id"].as_i64().unwrap());

    clock.seconds.store(2_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id_a}/start"),
        None,
    )
    .await;
    clock.seconds.store(3_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id_b}/start"),
        None,
    )
    .await;

    let (_, list) = request(&router, Method::GET, "/api/activities", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list[0]["running_since"], Value::Null, "A must be paused");
    assert_eq!(list[0]["total_seconds"], 1_000, "A ran 2000→3000");
    assert_eq!(list[1]["running_since"], 3_000, "B is now running");
}

#[tokio::test]
async fn pausing_then_resuming_keeps_the_frozen_time() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    // Run 2_000→2_500, pause (frozen at 500), resume, run again.
    clock.seconds.store(2_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(2_500, Ordering::SeqCst);
    let (_, paused) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    assert_eq!(paused["paused_seconds"], 500);
    assert_eq!(paused["running_since"], Value::Null);

    clock.seconds.store(3_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    let (_, running) = request(&router, Method::GET, "/api/activities", None).await;
    assert_eq!(running[0]["paused_seconds"], 500, "bank kept while running");
    assert_eq!(running[0]["running_since"], 3_000);
    assert_eq!(
        running[0]["total_seconds"], 500,
        "bank counts, live part extra"
    );

    clock.seconds.store(3_400, Ordering::SeqCst);
    let (_, paused_again) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    assert_eq!(paused_again["paused_seconds"], 900, "500 + 400");
}

#[tokio::test]
async fn stopping_clears_the_frozen_time() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    clock.seconds.store(2_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(2_500, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    clock.seconds.store(3_000, Ordering::SeqCst);
    let (_, stopped) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/stop"),
        None,
    )
    .await;
    assert_eq!(stopped["paused_seconds"], 0);
    assert_eq!(stopped["total_seconds"], 500, "closed segments remain");
}

#[tokio::test]
async fn pausing_without_a_running_session_returns_404() {
    let router = test_app(FakeClock::at(1_000));
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();
    let (status, _) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn start_on_missing_activity_returns_404() {
    let router = test_app(FakeClock::at(1_000));
    let (status, _) = request(&router, Method::POST, "/api/activities/999/start", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn today_seconds_respect_the_day_boundary() {
    let clock = FakeClock::at(10_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    // Session from 10_000 to 12_000 with "midnight" at 10_500:
    // only the last 1_500 seconds fall inside today's window.
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(12_000, Ordering::SeqCst);
    clock.set_day_start(10_500);
    let (_, after_pause) = request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;

    assert_eq!(after_pause["total_seconds"], 2_000);
    assert_eq!(
        after_pause["today_seconds"], 1_500,
        "only the part after local midnight counts as today"
    );
}

#[tokio::test]
async fn a_running_session_is_included_in_totals() {
    let clock = FakeClock::at(1_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    clock.seconds.store(2_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(3_000, Ordering::SeqCst);

    let (_, list) = request(&router, Method::GET, "/api/activities", None).await;
    assert_eq!(list[0]["total_seconds"], 1_000, "running time counts");
    assert_eq!(list[0]["today_seconds"], 1_000);
}

#[tokio::test]
async fn entries_from_before_today_do_not_count_into_today() {
    let clock = FakeClock::at(100_000);
    let router = test_app(clock.clone());
    let created = create_activity(&router, "A").await;
    let id = created["id"].as_i64().unwrap();

    // A completed session long before today's window (midnight at 50_000).
    clock.seconds.store(10_000, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/start"),
        None,
    )
    .await;
    clock.seconds.store(10_500, Ordering::SeqCst);
    request(
        &router,
        Method::POST,
        &format!("/api/activities/{id}/pause"),
        None,
    )
    .await;
    clock.set_day_start(50_000);

    let (_, list) = request(&router, Method::GET, "/api/activities", None).await;
    assert_eq!(list[0]["total_seconds"], 500);
    assert_eq!(
        list[0]["today_seconds"], 0,
        "session ended before day start"
    );
}
