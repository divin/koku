//! HTTP API for koku.
//!
//! The handlers are thin wrappers around the functions in [`crate::db`]:
//! they parse the request, call one database function, and turn the result
//! into either a JSON response or an HTTP error.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use rusqlite::Connection;
use serde::Deserialize;

use crate::db::{self, ActivityView};

type SharedDb = Arc<Mutex<Connection>>;
type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
type DayStartFn = Arc<dyn Fn(i64) -> i64 + Send + Sync>;

/// State shared by all handlers.
#[derive(Clone)]
pub struct AppState {
    /// The single SQLite connection. A mutex is enough: this is a
    /// single-user app, so there is no meaningful write contention.
    pub db: SharedDb,
    /// Returns the current time as unix seconds. Injectable for tests.
    pub now: Clock,
    /// Maps "now" to the unix timestamp of local midnight. Injectable for
    /// tests so day-boundary logic can be tested deterministically.
    pub day_start: DayStartFn,
}

impl AppState {
    /// Real production state: opens the database and uses the system clock.
    pub fn open(path: &str) -> Result<AppState, rusqlite::Error> {
        let conn = db::open(path)?;
        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            now: Arc::new(|| chrono::Utc::now().timestamp()),
            day_start: Arc::new(local_day_start),
        })
    }

    /// Test state with an in-memory database and injectable clocks.
    pub fn for_tests(now: Clock, day_start: DayStartFn) -> Self {
        let conn = Connection::open_in_memory().expect("in-memory db always opens");
        db::init(&conn).expect("schema always creates");
        Self {
            db: Arc::new(Mutex::new(conn)),
            now,
            day_start,
        }
    }
}

/// Unix timestamp of local midnight for the day containing `now`.
fn local_day_start(now: i64) -> i64 {
    use chrono::TimeZone;
    let local = chrono::Local;
    let today = local
        .timestamp_opt(now, 0)
        .single()
        .expect("unix seconds always map to a local time")
        .date_naive();
    local
        .from_local_datetime(&today.and_hms_opt(0, 0, 0).expect("midnight is valid"))
        .single()
        .expect("midnight maps to exactly one local time")
        .timestamp()
}

/// Errors that handlers can produce, mapped onto HTTP statuses.
enum ApiError {
    NotFound(&'static str),
    BadRequest(&'static str),
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        ApiError::Database(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            ApiError::NotFound(message) => (StatusCode::NOT_FOUND, message),
            ApiError::BadRequest(message) => (StatusCode::BAD_REQUEST, message),
            ApiError::Database(error) => {
                eprintln!("koku: database error: {error:?}");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal database error")
            }
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

/// Runs `query` while holding the database lock.
fn with_db<T>(
    state: &AppState,
    query: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
) -> ApiResult<T> {
    let mut conn = state.db.lock().expect("db lock is never poisoned");
    Ok(query(&mut conn)?)
}

#[derive(Deserialize)]
struct ActivityName {
    name: String,
}

impl ActivityName {
    fn trimmed(&self) -> Result<&str, ApiError> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            Err(ApiError::BadRequest("name must not be empty"))
        } else {
            Ok(trimmed)
        }
    }
}

async fn list_activities(State(state): State<AppState>) -> ApiResult<Json<Vec<ActivityView>>> {
    let now = (state.now)();
    let day_start = (state.day_start)(now);
    with_db(&state, |conn| db::list_activities(conn, now, day_start)).map(Json)
}

async fn create_activity(
    State(state): State<AppState>,
    Json(payload): Json<ActivityName>,
) -> Result<(StatusCode, Json<ActivityView>), ApiError> {
    let name = payload.trimmed()?;
    let now = (state.now)();
    with_db(&state, |conn| db::create_activity(conn, name, now))
        .map(|view| (StatusCode::CREATED, Json(view)))
}

async fn rename_activity(
    State(state): State<AppState>,
    Path(activity_id): Path<i64>,
    Json(payload): Json<ActivityName>,
) -> Result<Json<ActivityView>, ApiError> {
    let name = payload.trimmed()?;
    let renamed = with_db(&state, |conn| db::rename_activity(conn, activity_id, name))?;
    if !renamed {
        return Err(ApiError::NotFound("activity not found"));
    }
    current_view(&state, activity_id).await
}

async fn delete_activity(
    State(state): State<AppState>,
    Path(activity_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let deleted = with_db(&state, |conn| db::delete_activity(conn, activity_id))?;
    if !deleted {
        return Err(ApiError::NotFound("activity not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn start_activity(
    State(state): State<AppState>,
    Path(activity_id): Path<i64>,
) -> Result<Json<ActivityView>, ApiError> {
    let started = with_db(&state, |conn| {
        db::start_activity(conn, activity_id, (state.now)())
    })?;
    if !started {
        return Err(ApiError::NotFound("activity not found"));
    }
    current_view(&state, activity_id).await
}

async fn pause_activity(
    State(state): State<AppState>,
    Path(activity_id): Path<i64>,
) -> Result<Json<ActivityView>, ApiError> {
    let paused = with_db(&state, |conn| {
        db::pause_activity(conn, activity_id, (state.now)())
    })?;
    if !paused {
        return Err(ApiError::NotFound("activity is not running"));
    }
    current_view(&state, activity_id).await
}

async fn stop_activity(
    State(state): State<AppState>,
    Path(activity_id): Path<i64>,
) -> Result<Json<ActivityView>, ApiError> {
    let stopped = with_db(&state, |conn| {
        db::stop_activity(conn, activity_id, (state.now)())
    })?;
    if !stopped {
        return Err(ApiError::NotFound("activity not found"));
    }
    current_view(&state, activity_id).await
}

/// Fetches one activity view after a mutation so the client can update a
/// single card without refetching the whole dashboard.
async fn current_view(state: &AppState, activity_id: i64) -> Result<Json<ActivityView>, ApiError> {
    let now = (state.now)();
    let day_start = (state.day_start)(now);
    let activities = with_db(state, |conn| db::list_activities(conn, now, day_start))?;
    let view = activities
        .into_iter()
        .find(|activity| activity.id == activity_id)
        .ok_or(ApiError::NotFound("activity not found"))?;
    Ok(Json(view))
}

async fn get_stats(State(state): State<AppState>) -> Result<Json<db::StatsView>, ApiError> {
    let now = (state.now)();
    // Heatmap covers the last 364 local days; the client takes the last
    // 7 of those for the bar chart.
    let day_starts = db::local_day_starts(now, 364);
    with_db(&state, |conn| db::stats(conn, now, &day_starts)).map(Json)
}

/// Builds the full application router: the JSON API plus the static Zola
/// site served as the fallback for everything else.
///
/// Returns a fully-stated router ready for `axum::serve`.
pub fn router(state: AppState, static_dir: PathBuf) -> Router {
    let api_routes = Router::new()
        .route(
            "/api/activities",
            get(list_activities).post(create_activity),
        )
        .route("/api/stats", get(get_stats))
        .route(
            "/api/activities/{id}",
            patch(rename_activity).delete(delete_activity),
        )
        .route("/api/activities/{id}/start", post(start_activity))
        .route("/api/activities/{id}/pause", post(pause_activity))
        .route("/api/activities/{id}/stop", post(stop_activity))
        .with_state(state);

    api_routes.fallback_service(
        tower_http::services::ServeDir::new(static_dir).append_index_html_on_directories(true),
    )
}
