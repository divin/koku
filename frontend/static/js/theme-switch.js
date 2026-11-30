// Kohaku theme switcher — ships as-is, no build step.
//
// Wires any element marked [data-set-theme] (typically buttons in a
// switcher, or a <select> whose options have theme names as values) to the
// three kohaku themes: paper / dusk / coal.
//
// Behavior:
//   - The chosen theme is persisted in localStorage under
//     KOHAKU_THEME_KEY (default "kohaku-theme", overridable via
//     data-storage-key on the root switcher element).
//   - On load, the stored theme is applied — call initThemeSwitch() from
//     your page script, or include this file with `defer`.
//   - The project's template is responsible for the pre-paint snippet in
//     <head> (set data-theme from storage before the stylesheet renders) so
//     reloading never flashes the default theme.
//
// Usage (buttons):
//   <div class="theme-switcher" role="group" aria-label="Theme">
//     <button class="button button--ghost" data-set-theme="paper">Paper</button>
//     <button class="button button--ghost" data-set-theme="dusk">Dusk</button>
//     <button class="button button--ghost" data-set-theme="coal">Coal</button>
//   </div>
//
// Usage (select):
//   <select data-set-theme aria-label="Theme">
//     <option value="paper">Paper</option>
//     <option value="dusk">Dusk</option>
//     <option value="coal">Coal</option>
//   </select>

(function () {
    "use strict";

    const THEME_KEY = "kohaku-theme";
    const THEMES = new Set(["paper", "dusk", "coal"]);

    function storage() {
        try {
            return window.localStorage;
        } catch {
            return null;
        }
    }

    // Returns the stored theme, or null when none/an unknown one is stored.
    function storedTheme() {
        const saved = storage() && storage().getItem(THEME_KEY);
        return THEMES.has(saved) ? saved : null;
    }

    // Applies the theme named by `theme`; persists it when it is a known
    // theme. Safe to call with any string.
    function applyTheme(theme) {
        if (!THEMES.has(theme)) {
            return;
        }
        document.documentElement.dataset.theme = theme;
        if (storage()) {
            storage().setItem(THEME_KEY, theme);
        }
    }

    // Syncs every switcher on the page to the current theme: buttons get
    // aria-pressed, selects get their value. Call after applying a theme.
    function syncSwitchers() {
        const current = document.documentElement.dataset.theme;
        document.querySelectorAll("[data-set-theme]").forEach((element) => {
            if (element.tagName === "SELECT") {
                element.value = current;
            } else {
                const pressed = element.dataset.setTheme === current;
                element.setAttribute("aria-pressed", String(pressed));
            }
        });
    }

    function wireSwitchers() {
        document.querySelectorAll("[data-set-theme]").forEach((element) => {
            if (element.tagName === "SELECT") {
                element.addEventListener("change", () =>
                    applyTheme(element.value),
                );
            } else {
                element.addEventListener("click", () =>
                    applyTheme(element.dataset.setTheme),
                );
            }
        });
    }

    // Public API, also run automatically when included with `defer`.
    function initThemeSwitch() {
        const saved = storedTheme();
        if (saved) {
            document.documentElement.dataset.theme = saved;
        }
        wireSwitchers();
        syncSwitchers();
    }

    window.kohakuTheme = { init: initThemeSwitch, apply: applyTheme, stored: storedTheme };

    if (document.readyState !== "loading") {
        initThemeSwitch();
    } else {
        document.addEventListener("DOMContentLoaded", initThemeSwitch);
    }
})();
