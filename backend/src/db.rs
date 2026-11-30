//! Core database logic for koku.
//!
//! Everything here is plain synchronous functions over a `rusqlite::Connection`
//! so it can be unit-tested without any HTTP layer. The HTTP handlers in
//! `api.rs` are thin wrappers around these functions.

use rusqlite::{Connection, OptionalExtension, Result, params};

/// One dashboard card as returned by `list_activities`.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ActivityView {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    /// All-time accumulated seconds, including any running session.
    pub total_seconds: i64,
    /// Seconds accumulated today (overlapping entries with today's window).
    pub today_seconds: i64,
    /// Unix seconds timestamp of the running entry, if this activity is running.
    pub running_since: Option<i64>,
}

/// Creates the schema and enables foreign keys.
pub fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS activities (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL,
             created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS time_entries (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             activity_id INTEGER NOT NULL REFERENCES activities(id) ON DELETE CASCADE,
             started_at INTEGER NOT NULL,
             ended_at INTEGER
         );",
    )
}

/// Opens a database file and initializes the schema.
pub fn open(path: &str) -> Result<Connection> {
    let conn = Connection::open(path)?;
    init(&conn)?;
    Ok(conn)
}

/// Lists all activities in creation order with their computed totals.
pub fn list_activities(conn: &Connection, now: i64, day_start: i64) -> Result<Vec<ActivityView>> {
    let mut statement = conn.prepare(
        "SELECT
             a.id, a.name, a.created_at,
             COALESCE((SELECT SUM(COALESCE(e.ended_at, :now) - e.started_at)
                       FROM time_entries e WHERE e.activity_id = a.id), 0),
             COALESCE((SELECT SUM(MIN(COALESCE(e.ended_at, :now), :now) - MAX(e.started_at, :day_start))
                       FROM time_entries e
                       WHERE e.activity_id = a.id
                         AND e.started_at <= :now
                         AND COALESCE(e.ended_at, :now) > :day_start), 0),
             (SELECT e2.started_at FROM time_entries e2
              WHERE e2.activity_id = a.id AND e2.ended_at IS NULL)
         FROM activities a
         ORDER BY a.id",
    )?;
    let rows = statement.query_map(
        rusqlite::named_params! { ":now": now, ":day_start": day_start },
        |row| {
            Ok(ActivityView {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                total_seconds: row.get(3)?,
                today_seconds: row.get(4)?,
                running_since: row.get(5)?,
            })
        },
    )?;
    rows.collect()
}

/// Returns true if the activity with this id exists.
pub fn activity_exists(conn: &Connection, activity_id: i64) -> Result<bool> {
    let found = conn
        .query_row(
            "SELECT 1 FROM activities WHERE id = ?1",
            [activity_id],
            |_| Ok(()),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Creates an activity and returns its view.
pub fn create_activity(conn: &Connection, name: &str, now: i64) -> Result<ActivityView> {
    conn.execute(
        "INSERT INTO activities (name, created_at) VALUES (?1, ?2)",
        params![name, now],
    )?;
    let id = conn.last_insert_rowid();
    Ok(ActivityView {
        id,
        name: name.to_string(),
        created_at: now,
        total_seconds: 0,
        today_seconds: 0,
        running_since: None,
    })
}

/// Renames an activity. Returns false if the activity does not exist.
pub fn rename_activity(conn: &Connection, activity_id: i64, name: &str) -> Result<bool> {
    let updated = conn.execute(
        "UPDATE activities SET name = ?1 WHERE id = ?2",
        params![name, activity_id],
    )?;
    Ok(updated > 0)
}

/// Deletes an activity and (via foreign keys) all of its time entries.
/// Returns false if the activity does not exist.
pub fn delete_activity(conn: &Connection, activity_id: i64) -> Result<bool> {
    let deleted = conn.execute("DELETE FROM activities WHERE id = ?1", [activity_id])?;
    Ok(deleted > 0)
}

/// Starts (or resumes) tracking for an activity.
///
/// Enforces the one-running-timer rule: any other running entry is paused
/// first. If this activity is already running, this is a no-op. Returns
/// false if the activity does not exist.
pub fn start_activity(conn: &mut Connection, activity_id: i64, now: i64) -> Result<bool> {
    if !activity_exists(conn, activity_id)? {
        return Ok(false);
    }
    let already_running = conn
        .query_row(
            "SELECT 1 FROM time_entries WHERE activity_id = ?1 AND ended_at IS NULL",
            [activity_id],
            |_| Ok(()),
        )
        .optional()?;
    if already_running.is_some() {
        return Ok(true);
    }
    let transaction = conn.transaction()?;
    transaction.execute(
        "UPDATE time_entries SET ended_at = ?1 WHERE ended_at IS NULL",
        params![now],
    )?;
    transaction.execute(
        "INSERT INTO time_entries (activity_id, started_at) VALUES (?1, ?2)",
        params![activity_id, now],
    )?;
    transaction.commit()?;
    Ok(true)
}

/// Pauses (stops) the running entry of an activity.
/// Returns false if the activity has no running entry.
pub fn pause_activity(conn: &Connection, activity_id: i64, now: i64) -> Result<bool> {
    let paused = conn.execute(
        "UPDATE time_entries SET ended_at = ?1 WHERE activity_id = ?2 AND ended_at IS NULL",
        params![now, activity_id],
    )?;
    Ok(paused > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        conn
    }

    #[test]
    fn created_activity_starts_with_zero_totals() {
        let conn = memory_db();
        let view = create_activity(&conn, "Japanese Study", 1_700_000_000).unwrap();
        assert_eq!(view.name, "Japanese Study");
        assert_eq!(view.total_seconds, 0);
        assert_eq!(view.today_seconds, 0);
        assert_eq!(view.running_since, None);
    }

    #[test]
    fn create_rejects_nothing_yet_names_are_stored_verbatim() {
        let conn = memory_db();
        let view = create_activity(&conn, "  spaced  ", 1).unwrap();
        assert_eq!(view.name, "  spaced  ");
    }

    #[test]
    fn start_creates_running_entry() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "Rust Practice", 100).unwrap();
        assert!(start_activity(&mut conn, view.id, 200).unwrap());
        let listed = list_activities(&conn, 200, 100).unwrap();
        assert_eq!(listed[0].running_since, Some(200));
    }

    #[test]
    fn start_is_a_no_op_when_already_running() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "Rust Practice", 100).unwrap();
        assert!(start_activity(&mut conn, view.id, 200).unwrap());
        assert!(start_activity(&mut conn, view.id, 300).unwrap());
        let listed = list_activities(&conn, 300, 100).unwrap();
        // The original running entry must still be there, started at 200.
        assert_eq!(listed[0].running_since, Some(200));
    }

    #[test]
    fn starting_a_second_activity_pauses_the_first() {
        let mut conn = memory_db();
        let a = create_activity(&conn, "A", 100).unwrap();
        let b = create_activity(&conn, "B", 100).unwrap();
        assert!(start_activity(&mut conn, a.id, 200).unwrap());
        assert!(start_activity(&mut conn, b.id, 300).unwrap());
        let listed = list_activities(&conn, 300, 100).unwrap();
        assert_eq!(listed[0].running_since, None, "A was paused");
        assert_eq!(listed[0].total_seconds, 100, "A ran from 200 to 300");
        assert_eq!(listed[1].running_since, Some(300));
    }

    #[test]
    fn pause_closes_the_running_entry() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        start_activity(&mut conn, view.id, 200).unwrap();
        assert!(pause_activity(&conn, view.id, 350).unwrap());
        let listed = list_activities(&conn, 350, 100).unwrap();
        assert_eq!(listed[0].running_since, None);
        assert_eq!(listed[0].total_seconds, 150);
    }

    #[test]
    fn pause_without_running_entry_returns_false() {
        let conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        assert!(!pause_activity(&conn, view.id, 350).unwrap());
    }

    #[test]
    fn start_and_pause_on_missing_activity_return_false() {
        let mut conn = memory_db();
        assert!(!start_activity(&mut conn, 999, 100).unwrap());
        assert!(!pause_activity(&conn, 999, 100).unwrap());
    }

    #[test]
    fn totals_count_completed_entries() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        // Two completed sessions: 100s and 50s.
        start_activity(&mut conn, view.id, 1_000).unwrap();
        pause_activity(&conn, view.id, 1_100).unwrap();
        start_activity(&mut conn, view.id, 2_000).unwrap();
        pause_activity(&conn, view.id, 2_050).unwrap();
        let listed = list_activities(&conn, 2_050, 1_000).unwrap();
        assert_eq!(listed[0].total_seconds, 150);
        assert_eq!(listed[0].today_seconds, 150, "all of it after day_start");
    }

    #[test]
    fn today_seconds_only_counts_the_part_inside_today() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        // Session from T to T+2000, day starts at T+1500 → only 500s today.
        start_activity(&mut conn, view.id, 1_000).unwrap();
        pause_activity(&conn, view.id, 3_000).unwrap();
        let listed = list_activities(&conn, 3_000, 2_500).unwrap();
        assert_eq!(listed[0].total_seconds, 2_000);
        assert_eq!(listed[0].today_seconds, 500);
    }

    #[test]
    fn today_seconds_include_a_running_session() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        start_activity(&mut conn, view.id, 1_000).unwrap();
        let listed = list_activities(&conn, 1_400, 1_000).unwrap();
        assert_eq!(listed[0].today_seconds, 400);
        assert_eq!(listed[0].total_seconds, 400);
    }

    #[test]
    fn entries_that_havent_started_yet_count_zero_today() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        start_activity(&mut conn, view.id, 1_000).unwrap();
        pause_activity(&conn, view.id, 2_000).unwrap();
        // Day starts after the whole entry happened.
        let listed = list_activities(&conn, 2_000, 5_000).unwrap();
        assert_eq!(listed[0].today_seconds, 0);
    }

    #[test]
    fn rename_updates_the_name() {
        let conn = memory_db();
        let view = create_activity(&conn, "Old", 100).unwrap();
        assert!(rename_activity(&conn, view.id, "New").unwrap());
        let listed = list_activities(&conn, 100, 100).unwrap();
        assert_eq!(listed[0].name, "New");
    }

    #[test]
    fn rename_missing_activity_returns_false() {
        let conn = memory_db();
        assert!(!rename_activity(&conn, 42, "New").unwrap());
    }

    #[test]
    fn delete_removes_activity_and_its_entries() {
        let mut conn = memory_db();
        let view = create_activity(&conn, "A", 100).unwrap();
        start_activity(&mut conn, view.id, 200).unwrap();
        assert!(delete_activity(&conn, view.id).unwrap());
        assert!(list_activities(&conn, 200, 100).unwrap().is_empty());
        let entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM time_entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(entries, 0, "cascade must remove the entries");
    }

    #[test]
    fn delete_missing_activity_returns_false() {
        let conn = memory_db();
        assert!(!delete_activity(&conn, 7).unwrap());
    }

    #[test]
    fn activities_are_listed_in_creation_order() {
        let conn = memory_db();
        create_activity(&conn, "first", 100).unwrap();
        create_activity(&conn, "second", 100).unwrap();
        let listed = list_activities(&conn, 100, 100).unwrap();
        assert_eq!(listed[0].name, "first");
        assert_eq!(listed[1].name, "second");
    }
}
