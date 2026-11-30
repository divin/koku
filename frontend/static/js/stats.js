// Koku stats page: a bar chart for the last 7 days and a tana-style
// GitHub-grid heatmap for the last 364 days. All data comes from
// GET /api/stats; rendering is plain DOM building.
"use strict";

const barsElement = document.querySelector("#bars");
const barsSummary = document.querySelector("#bars-summary");
const heatmapElement = document.querySelector("#heatmap");
const heatmapSummary = document.querySelector("#heatmap-summary");
const loadingElement = document.querySelector("#loading");
const errorElement = document.querySelector("#error");

/** Calls the API and throws a readable error on failure. */
async function api(path) {
  const response = await fetch(path);
  if (!response.ok) {
    let message = response.statusText;
    try {
      message = (await response.json()).error ?? message;
    } catch {
      // No JSON body; keep the status text.
    }
    throw new Error(message);
  }
  return response.json();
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

/** 0..4 heatmap intensity from tracked seconds in a day. */
function level(totalSeconds) {
  if (totalSeconds <= 0) return 0;
  if (totalSeconds < 30 * 60) return 1;
  if (totalSeconds < 60 * 60) return 2;
  if (totalSeconds < 2 * 60 * 60) return 3;
  return 4;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

/** Formats an ISO date ("2026-11-30") like "Sun 30 Nov". */
function formatDate(isoDate) {
  const date = new Date(`${isoDate}T00:00:00`);
  const weekday = date.toLocaleDateString(undefined, { weekday: "short" });
  const day = date.toLocaleDateString(undefined, { day: "numeric" });
  const month = date.toLocaleDateString(undefined, { month: "short" });
  return `${weekday} ${day} ${month}`;
}

/**
 * Bar chart: one column per day, height proportional to the busiest day.
 * Segments are colored per activity (stable across columns).
 */
function renderBars(recentDays) {
  // Stable palette index per activity id, in order of first appearance.
  const paletteIndex = new Map();
  for (const day of recentDays) {
    for (const [activityId] of day.per_activity) {
      if (!paletteIndex.has(activityId)) {
        paletteIndex.set(activityId, paletteIndex.size % 6);
      }
    }
  }
  const busiest = Math.max(1, ...recentDays.map((day) =>
    day.per_activity.reduce((sum, [, seconds]) => sum + seconds, 0)
  ));
  barsElement.replaceChildren();
  for (const day of recentDays) {
    const column = element("div", "bar-column");
    const stack = element("div", "bar-stack");
    for (const [activityId, seconds] of day.per_activity) {
      const segment = element("div", `bar-segment palette-${paletteIndex.get(activityId)}`);
      segment.style.height = `${(seconds / busiest) * 100}%`;
      stack.append(segment);
    }
    stack.title = day.per_activity.length
      ? `${formatDate(day.date)}: ` +
        day.per_activity.map(([id, s]) => `#${id} ${formatDuration(s)}`).join(", ")
      : `${formatDate(day.date)}: nothing tracked`;
    column.append(stack, element("span", "bar-label", day.date.slice(8)));
    barsElement.append(column);
  }
  const weekTotal = recentDays.reduce(
    (sum, day) => sum + day.per_activity.reduce((s, [, seconds]) => s + seconds, 0),
    0
  );
  barsSummary.textContent = `${formatDuration(weekTotal)} tracked in the last 7 days`;
}

/**
 * Heatmap: 7 rows (Mon..Sun) × week columns, like a GitHub contribution
 * grid, with month labels on top. Same table structure as tana's.
 */
function renderHeatmap(days) {
  const firstDate = new Date(`${days[0].date}T00:00:00`);
  const firstRow = (firstDate.getUTCDay() + 6) % 7; // Monday-based rows
  const weekCount = Math.ceil((firstRow + days.length) / 7);
  const cells = Array.from({ length: 7 }, () => Array(weekCount).fill(null));
  const monthLabels = Array(weekCount).fill("");
  let previousMonth = "";
  for (let index = 0; index < days.length; index += 1) {
    const monthKey = days[index].date.slice(0, 7);
    if (monthKey !== previousMonth) {
      const date = new Date(`${days[index].date}T00:00:00`);
      monthLabels[Math.floor((firstRow + index) / 7)] =
        date.toLocaleDateString(undefined, { month: "short" });
      previousMonth = monthKey;
    }
    const position = firstRow + index;
    cells[position % 7][Math.floor(position / 7)] = days[index];
  }

  const table = element("table");
  const tableHead = element("thead");
  const monthRow = element("tr");
  monthRow.append(element("th", "activity-day-label"));
  for (const month of monthLabels) {
    monthRow.append(element("th", "activity-month-label", month));
  }
  tableHead.append(monthRow);

  const tableBody = element("tbody");
  const weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  for (let rowIndex = 0; rowIndex < 7; rowIndex += 1) {
    const row = element("tr");
    row.append(element("th", "activity-day-label", weekdays[rowIndex]));
    for (const day of cells[rowIndex]) {
      const cell = element("td");
      if (day === null) {
        cell.setAttribute("aria-hidden", "true");
      } else {
        const cellLevel = level(day.total_seconds);
        cell.className = `activity-cell activity-level-${cellLevel}`;
        const label = day.total_seconds > 0
          ? `${formatDate(day.date)}: ${formatDuration(day.total_seconds)}`
          : formatDate(day.date);
        cell.title = label;
        cell.setAttribute("aria-label", label);
      }
      row.append(cell);
    }
    tableBody.append(row);
  }
  table.append(tableHead, tableBody);
  heatmapElement.replaceChildren(table);

  const total = days.reduce((sum, day) => sum + day.total_seconds, 0);
  const activeDays = days.filter((day) => day.total_seconds > 0).length;
  heatmapSummary.textContent =
    `${formatDuration(total)} across ${activeDays} of ${days.length} days`;
}

api("/api/stats")
  .then((stats) => {
    loadingElement.hidden = true;
    renderBars(stats.recent_days);
    renderHeatmap(stats.days);
  })
  .catch((error) => {
    loadingElement.hidden = true;
    errorElement.textContent = `koku is unreachable: ${error.message}`;
    errorElement.hidden = false;
  });
