// Koku stats page: a bar chart for the last 7 days and a tana-style
// GitHub-grid heatmap for the last 364 days. All data comes from
// GET /api/stats; rendering is plain DOM building.
//
// A legend of activity chips doubles as a filter: clicking a chip toggles
// that activity in both charts.
"use strict";

const barsElement = document.querySelector("#bars");
const barsSummary = document.querySelector("#bars-summary");
const barsEmpty = document.querySelector("#bars-empty");
const heatmapElement = document.querySelector("#heatmap");
const monthsElement = document.querySelector("#heatmap-months");
const heatmapSummary = document.querySelector("#heatmap-summary");
const legendElement = document.querySelector("#legend");
const loadingElement = document.querySelector("#loading");
const heatmapScrollElement = document.querySelector("#heatmap-scroll");
if (heatmapScrollElement) {
  heatmapScrollElement.addEventListener("scroll", updateScrollHint, { passive: true });
  window.addEventListener("resize", updateScrollHint);
}
const errorElement = document.querySelector("#error");

let statsData = null;
// Activity ids currently visible in the charts. Filled with every id on
// load; emptying it shows no data at all.
const selected = new Set();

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

/** Formats a duration as e.g. "2h 05m", "45m", or "9s" (sub-minute). */
function formatDuration(totalSeconds) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours > 0) {
    return `${hours}h ${String(minutes).padStart(2, "0")}m`;
  }
  if (minutes === 0) {
    return `${seconds}s`;
  }
  return `${minutes}m`;
}

/**
 * Heatmap intensity thresholds, computed from the visible data: quartiles
 * over the nonzero day totals. This makes the scale per-card — filtering
 * to a quiet activity still spreads its days across levels 1–4.
 *
 * Returns null when nothing is visible.
 */
function levelThresholds(visibleSeconds) {
  const nonzero = visibleSeconds.filter((seconds) => seconds > 0).sort((a, b) => a - b);
  if (nonzero.length === 0) return null;
  const quantile = (fraction) =>
    nonzero[Math.min(nonzero.length - 1, Math.floor(fraction * nonzero.length))];
  return [quantile(0.25), quantile(0.5), quantile(0.75)];
}

/** 0..4 heatmap intensity against the computed thresholds. */
function levelFor(seconds, thresholds) {
  if (seconds <= 0 || thresholds === null) return 0;
  const [first, second, third] = thresholds;
  if (seconds <= first) return 1;
  if (seconds <= second) return 2;
  if (seconds <= third) return 3;
  return 4;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

/** Stable palette class for an activity, by its position in the API list. */
function paletteClass(activityId) {
  const index = statsData.activities.findIndex(
    (activity) => activity.id === activityId
  );
  return `palette-${(index < 0 ? 0 : index) % 6}`;
}

function activityName(activityId) {
  const found = statsData.activities.find(
    (activity) => activity.id === activityId
  );
  return found ? found.name : `#${activityId}`;
}

/** Seconds on `day` for the selected activities. */
function selectedSeconds(day) {
  return day.per_activity
    .filter(([id]) => selected.has(id))
    .reduce((sum, [, seconds]) => sum + seconds, 0);
}

/** Formats an ISO date ("2026-11-30") like "Sun 30 Nov". */
function formatDate(isoDate) {
  const date = new Date(`${isoDate}T00:00:00`);
  const weekday = date.toLocaleDateString(undefined, { weekday: "short" });
  const day = date.toLocaleDateString(undefined, { day: "numeric" });
  const month = date.toLocaleDateString(undefined, { month: "short" });
  return `${weekday} ${day} ${month}`;
}

/** Legend chips: one per activity, click to show/hide it in both charts. */
function renderLegend() {
  legendElement.replaceChildren();
  for (const activity of statsData.activities) {
    const chip = element("button", "chip");
    if (!selected.has(activity.id)) {
      chip.classList.add("off");
    }
    const swatch = element("span", `chip-swatch ${paletteClass(activity.id)}`);
    chip.append(swatch, element("span", "chip-name", activity.name));
    chip.title = selected.has(activity.id)
      ? "Hide in charts"
      : "Show in charts";
    chip.addEventListener("click", () => {
      if (selected.has(activity.id)) {
        selected.delete(activity.id);
      } else {
        selected.add(activity.id);
      }
      renderLegend();
      renderBars();
      renderHeatmap();
    });
    legendElement.append(chip);
  }
}

/** Bar chart: one column per day, stacked segments per visible activity. */
function renderBars() {
  const days = statsData.days.slice(-7);
  const busiest = Math.max(1, ...days.map(selectedSeconds));
  barsElement.replaceChildren();
  let visibleTotal = 0;
  for (const day of days) {
    const visible = day.per_activity.filter(([id]) => selected.has(id));
    const dayTotal = visible.reduce((sum, [, seconds]) => sum + seconds, 0);
    visibleTotal += dayTotal;

    const column = element("div", "bar-column");
    const stack = element("div", "bar-stack");
    for (const [activityId, seconds] of visible) {
      const segment = element(
        "div",
        `bar-segment ${paletteClass(activityId)}`
      );
      segment.style.height = `${(seconds / busiest) * 100}%`;
      stack.append(segment);
    }
    stack.title = visible.length
      ? `${formatDate(day.date)}: ` +
        visible
          .map(([id, s]) => `${activityName(id)} ${formatDuration(s)}`)
          .join(", ")
      : `${formatDate(day.date)}: nothing tracked`;
    column.append(stack, element("span", "bar-label", day.date.slice(8)));
    barsElement.append(column);
  }
  barsSummary.textContent = `${formatDuration(visibleTotal)} tracked in the last 7 days`;
  if (barsEmpty) barsEmpty.hidden = visibleTotal > 0;
}

/**
 * Heatmap: 7 rows (Mon..Sun) × week columns, like a GitHub contribution
 * grid, with month labels on top. Builds the canonical kohaku labelled
 * grid: a month row (JS sets each label's column span), a day-label
 * column (static in the template), and one cell span per day in column
 * flow. Partial weeks get invisible placeholder spans so every day lands
 * in its weekday row.
 */
function renderHeatmap() {
  const days = statsData.days;
  // Visible day totals first — the intensity scale derives from them.
  const visibleSeconds = days.map(selectedSeconds);
  const thresholds = levelThresholds(visibleSeconds);
  const firstDate = new Date(`${days[0].date}T00:00:00`);
  const firstRow = (firstDate.getUTCDay() + 6) % 7; // Monday-based rows
  const weekCount = Math.ceil((firstRow + days.length) / 7);

  // Month labels: the week column each month first appears in, then spanned
  // up to the next month's first week (or the end of the rendered range).
  const monthLabels = [];
  let previousMonth = "";
  for (let index = 0; index < days.length; index += 1) {
    const monthKey = days[index].date.slice(0, 7);
    if (monthKey !== previousMonth) {
      const date = new Date(`${days[index].date}T00:00:00`);
      monthLabels.push({
        week: Math.floor((firstRow + index) / 7),
        name: date.toLocaleDateString(undefined, { month: "short" }),
      });
      previousMonth = monthKey;
    }
  }
  monthsElement.replaceChildren();
  for (let i = 0; i < monthLabels.length; i += 1) {
    const nextWeek = i + 1 < monthLabels.length
      ? monthLabels[i + 1].week
      : weekCount;
    const label = element(
      "span",
      "activity-month-label",
      monthLabels[i].name
    );
    label.style.gridColumn = `span ${nextWeek - monthLabels[i].week}`;
    monthsElement.append(label);
  }

  const placeholder = () => {
    const node = document.createElement("span");
    node.setAttribute("aria-hidden", "true");
    return node;
  };

  // One cell span per day, in column-flow order (7 rows per week column).
  heatmapElement.replaceChildren();
  for (let row = 0; row < firstRow; row += 1) {
    heatmapElement.append(placeholder());
  }
  for (let index = 0; index < days.length; index += 1) {
    const seconds = visibleSeconds[index];
    const cell = element(
      "span",
      `activity-cell activity-level-${levelFor(seconds, thresholds)}`
    );
    const label = seconds > 0
      ? `${formatDate(days[index].date)}: ${formatDuration(seconds)}`
      : formatDate(days[index].date);
    cell.title = label;
    cell.setAttribute("aria-label", label);
    heatmapElement.append(cell);
  }
  const trailing = (7 - ((firstRow + days.length) % 7)) % 7;
  for (let i = 0; i < trailing; i += 1) {
    heatmapElement.append(placeholder());
  }

  const total = days.reduce((sum, day) => sum + selectedSeconds(day), 0);
  const activeDays = days.filter((day) => selectedSeconds(day) > 0).length;
  heatmapSummary.textContent =
    `${formatDuration(total)} across ${activeDays} of ${days.length} days`;

  updateScrollHint();
}

/**
 * Scroll affordance for the heatmap: show a right-edge fade while content
 * hides beyond the viewport; drop it at (or near) the scroll end.
 */
function updateScrollHint() {
  if (!heatmapScrollElement) return;
  const more =
    heatmapScrollElement.scrollWidth >
    heatmapScrollElement.clientWidth + 4 &&
    heatmapScrollElement.scrollLeft <
      heatmapScrollElement.scrollWidth - heatmapScrollElement.clientWidth - 4;
  heatmapScrollElement.classList.toggle("has-more", more);
}

api("/api/stats")
  .then((data) => {
    statsData = data;
    for (const activity of data.activities) {
      selected.add(activity.id);
    }
    loadingElement.hidden = true;
    if (data.activities.length === 0) {
      errorElement.textContent = "No activities yet — add one on the dashboard.";
      errorElement.hidden = false;
    }
    renderLegend();
    renderBars();
    renderHeatmap();
  })
  .catch((error) => {
    loadingElement.hidden = true;
    errorElement.textContent = `koku is unreachable: ${error.message}`;
    errorElement.hidden = false;
  });
