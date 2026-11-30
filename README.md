# Koku ⏱

**Koku (刻, "a moment" in old Japanese timekeeping) is a tiny self-hosted study-time tracker.** Define an activity ("Japanese Study"), get a card with play/pause/stop, and every session is stored in SQLite. Totals show on the card; stats come later.

AI tools were used during development.

## How it works

- **Backend** (`backend/`): Rust + axum + rusqlite. Serves the JSON API and the built Zola site from one process. Server-authoritative timing: pressing play inserts a `time_entries` row with `started_at`; pause and stop close it with `ended_at`. Only one timer runs at a time — starting a new card pauses the running one. Elapsed time is always computed from timestamps, so a crashed browser loses nothing.
- **Frontend** (`frontend/`): Zola-built static shell; vanilla JS renders the cards and talks to the API.

## Schema

```sql
activities (id, name, created_at)
time_entries (id, activity_id, started_at, ended_at)
```

## API

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/activities` | cards with all-time + today totals and any running entry |
| POST | `/api/activities` | create (name is trimmed, non-empty) |
| PATCH | `/api/activities/{id}` | rename |
| DELETE | `/api/activities/{id}` | delete (cascades to entries) |
| POST | `/api/activities/{id}/start` | play (pauses any other running timer) |
| POST | `/api/activities/{id}/pause` | pause — closes the segment, banks the time |
| POST | `/api/activities/{id}/stop` | stop — closes the segment and clears the bank |

## Configuration (environment)

| Variable | Default | Meaning |
|---|---|---|
| `KOKU_DB` | `koku.sqlite3` | SQLite file location |
| `KOKU_STATIC_DIR` | `../frontend/public` | built Zola site to serve |
| `KOKU_PORT` | `8000` | listen port |
| `TZ` | host default | day boundary for "today" totals |

## Development

```sh
just run      # dev server on :8000, throwaway data
just          # fmt + lint + check + test
just test     # backend tests (32) with the frontend built first
```

## Deployment

```sh
docker compose up -d --build
```

The container runs as UID 10001 and stores data in the mounted `./koku-data` volume.

## Roadmap

- v2: per-day/week stats on the dashboard (the schema already supports it)
- later: manual time correction, activity reordering, heatmap/streaks
