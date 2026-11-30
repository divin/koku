// Koku dashboard: fetches activities from the API, renders one card per
// activity, and keeps a running card's elapsed time ticking locally.
"use strict";

const cardsElement = document.querySelector("#cards");
const errorElement = document.querySelector("#error");
const form = document.querySelector("#new-activity");
const nameInput = document.querySelector("#new-activity-name");

// The most recent activity data from the server. Elapsed time of a running
// card is computed locally between refreshes.
let activities = [];

/** Calls the API and throws a readable error on failure. */
async function api(path, options = {}) {
  const response = await fetch(path, {
    headers: { "Content-Type": "application/json" },
    ...options,
  });
  if (!response.ok) {
    let message = response.statusText;
    try {
      message = (await response.json()).error ?? message;
    } catch {
      // No JSON body; keep the status text.
    }
    throw new Error(message);
  }
  return response.status === 204 ? null : response.json();
}

/** Formats a duration as e.g. "2h 05m" or "45m" (no seconds). */
function formatDuration(totalSeconds) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  return `${minutes}m`;
}

/** Formats a duration as a ticking clock, e.g. "4:12" or "1:04:12". */
function formatLive(totalSeconds) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = String(seconds % 60).padStart(2, "0");
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${rest}`;
  }
  return `${minutes}:${rest}`;
}

/** Seconds elapsed for the currently running session. */
function elapsedSeconds(activity) {
  if (!activity.running_since) return 0;
  return Date.now() / 1000 - activity.running_since;
}

function showServerError(error) {
  errorElement.textContent = `koku is unreachable: ${error.message}`;
  errorElement.hidden = false;
}

function clearServerError() {
  errorElement.hidden = true;
}

/** Reloads everything from the server and re-renders all cards. */
async function refresh() {
  activities = await api("/api/activities");
  render();
}

/** (Re)builds all cards. Cheap enough for a personal dashboard. */
function render() {
  cardsElement.replaceChildren();
  for (const activity of activities) {
    cardsElement.append(buildCard(activity));
  }
}

function buildCard(activity) {
  const running = Boolean(activity.running_since);
  const paused = !running && activity.paused_seconds > 0;
  const card = document.createElement("article");
  card.className = running ? "card running" : paused ? "card paused" : "card";

  const title = document.createElement("h2");
  title.textContent = activity.name;
  card.append(title);

  const totals = document.createElement("p");
  totals.className = "totals";
  totals.textContent =
    `${formatDuration(activity.total_seconds)} total · ` +
    `${formatDuration(activity.today_seconds)} today`;
  card.append(totals);

  // Live display: while running it ticks on top of the banked seconds;
  // while paused it is frozen at the banked seconds.
  const live = document.createElement("p");
  live.className = "elapsed";
  if (running || paused) {
    const banked = activity.paused_seconds;
    const liveSeconds = running ? banked + elapsedSeconds(activity) : banked;
    live.textContent = formatLive(liveSeconds);
  }
  card.append(live);

  const actions = document.createElement("div");
  actions.className = "actions";
  const playPauseButton = document.createElement("button");
  playPauseButton.className = running ? "pause" : "play";
  playPauseButton.textContent = running ? "⏸ Pause" : paused ? "▶ Resume" : "▶ Play";
  playPauseButton.addEventListener("click", async () => {
    const action = activity.running_since ? "pause" : "start";
    await withServer(`/api/activities/${activity.id}/${action}`, { method: "POST" });
  });

  const stopButton = document.createElement("button");
  stopButton.className = "stop";
  stopButton.textContent = "⏹ Stop";
  stopButton.disabled = !running && !paused;
  stopButton.addEventListener("click", async () => {
    await withServer(`/api/activities/${activity.id}/stop`, { method: "POST" });
  });
  actions.append(playPauseButton, stopButton);
  card.append(actions);

  const meta = document.createElement("div");
  meta.className = "meta";
  const renameButton = document.createElement("button");
  renameButton.className = "rename";
  renameButton.textContent = "✏ Rename";
  renameButton.addEventListener("click", async () => {
    const newName = window.prompt("New name", activity.name);
    if (newName && newName.trim()) {
      await withServer(`/api/activities/${activity.id}`, {
        method: "PATCH",
        body: JSON.stringify({ name: newName }),
      });
    }
  });

  const deleteButton = document.createElement("button");
  deleteButton.className = "delete";
  deleteButton.textContent = "🗑 Delete";
  deleteButton.addEventListener("click", async () => {
    if (window.confirm(`Delete "${activity.name}" and all its tracked time?`)) {
      await withServer(`/api/activities/${activity.id}`, { method: "DELETE" });
    }
  });
  meta.append(renameButton, deleteButton);
  card.append(meta);

  return card;
}

/** Performs an action, then refreshes the dashboard. */
async function withServer(path, options) {
  clearServerError();
  try {
    await api(path, options);
    await refresh();
  } catch (error) {
    showServerError(error);
  }
}

/** Updates only the running cards' elapsed displays, once per second. */
setInterval(() => {
  for (let i = 0; i < activities.length; i++) {
    const live = cardsElement.children[i]?.querySelector(".elapsed");
    if (live && activities[i].running_since) {
      const banked = activities[i].paused_seconds;
      live.textContent = formatLive(banked + elapsedSeconds(activities[i]));
    }
  }
}, 1000);

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const name = nameInput.value;
  if (!name.trim()) return;
  nameInput.value = "";
  await withServer("/api/activities", {
    method: "POST",
    body: JSON.stringify({ name }),
  });
});

refresh().catch(showServerError);
