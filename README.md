# Koku ⏱

**Koku (刻, "a moment" in old Japanese timekeeping) is a tiny self-hosted time tracker.** You define activities — a work session, practice, chores — and get one card each with play/pause/stop. Every tracked session is stored in a single SQLite file on your own host, card totals update live, and nothing ever leaves your machine. There is no login and no cloud: Koku is meant for a trusted home network.

AI tools were used during development.

## 🧭 How it works

```mermaid
flowchart LR
    A[Zola-built page<br/>+ vanilla JS] -->|JSON API| B[Rust axum backend]
    B --> C[(SQLite database)]
```

- **Backend** (`backend/`): Rust + axum + rusqlite. One process serves the JSON API and the built Zola site.
- **Server-authoritative timing:** pressing play inserts a `time_entries` row with `started_at`; pause and stop close it with `ended_at`. Only one timer runs at a time — starting a new card pauses the running one. Elapsed time is always computed from timestamps, so a crashed browser or closed tab loses nothing.
- **Frontend** (`frontend/`): a Zola-built static shell; vanilla JavaScript renders the cards and talks to the API. No build step beyond Zola, no framework.

## 🚀 Quick start (Docker)

1. Copy `example.env` to `.env` (everything in it is optional; `TZ` sets the day boundary for "today" totals).
2. Create the host data directory. Compose runs the container as non-root UID/GID `10001:10001`, and the mounted `/data` directory must be writable by it:

   ```sh
   mkdir -p ./koku-data
   sudo chown -R 10001:10001 ./koku-data
   ```

3. Build and start:

   ```sh
   docker compose up -d --build
   ```

4. Open <http://localhost:8000>, type an activity name, and press **Add**.

## 🛠️ Quick start (local)

Prerequisites: [Rust](https://rustup.rs), [Node.js](https://nodejs.org), [Zola 0.23.6](https://www.getzola.org), and [`just`](https://just.systems/). Then from the repository root:

```sh
just run    # builds the frontend, starts the backend on http://localhost:8000
```

Local runs use throwaway data (the default SQLite path next to the backend) — production data lives only in the mounted `/data` volume.

## 📥 API

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/activities` | cards with all-time + today totals and any running entry |
| POST | `/api/activities` | create (name is trimmed, non-empty) |
| PATCH | `/api/activities/{id}` | rename |
| DELETE | `/api/activities/{id}` | delete (cascades to entries) |
| POST | `/api/activities/{id}/start` | play (pauses any other running timer) |
| POST | `/api/activities/{id}/pause` | pause — closes the segment, banks the time |
| POST | `/api/activities/{id}/stop` | stop — closes the segment and clears the bank |

Database schema: `activities (id, name, created_at)` and `time_entries (id, activity_id, started_at, ended_at)`.

## ⚙️ Configuration (environment)

| Variable | Default | Meaning |
|---|---|---|
| `KOKU_DB` | `koku.sqlite3` | SQLite file location |
| `KOKU_STATIC_DIR` | `../frontend/public` | built Zola site to serve |
| `KOKU_PORT` | `8000` | listen port |
| `TZ` | host default | day boundary for "today" totals |

## 🧪 Development

Use Rust, Node.js, Zola 0.23.6, and [`just`](https://just.systems/). From the repository root:

```sh
just              # format, lint, check, and test everything
just test         # backend tests (frontend is built first)
just check        # cargo check + node --check + Zola template check
just frontend-build  # build the static frontend into frontend/public
```

## 🗺️ Roadmap

- v2: per-day/week stats on the dashboard (the schema already supports it)
- later: manual time correction, activity reordering, heatmap/streaks

## 📄 License

Licensed under the GNU Affero General Public License v3.0 — see [LICENSE](LICENSE).
