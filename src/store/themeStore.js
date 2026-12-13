// ponytail: port 1:1 dari 9router src/store/themeStore.js (Zustand persist -> Pinia).
// Persist key "theme" sama persis supaya layout.js asal (pre-paint script di index.html) tetap kompatibel.
import { defineStore } from "pinia";

const THEME_CONFIG = { storageKey: "theme", defaultTheme: "system" };

function applyTheme(theme) {
  if (typeof window === "undefined") return;
  const root = document.documentElement;
  const systemTheme = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  const effectiveTheme = theme === "system" ? systemTheme : theme;
  if (effectiveTheme === "dark") root.classList.add("dark");
  else root.classList.remove("dark");
}

function persistTheme(theme) {
  try {
    localStorage.setItem(THEME_CONFIG.storageKey, JSON.stringify({ state: { theme }, version: 0 }));
  } catch {}
}

function readPersistedTheme() {
  try {
    const raw = localStorage.getItem(THEME_CONFIG.storageKey);
    if (!raw) return THEME_CONFIG.defaultTheme;
    const theme = (JSON.parse(raw).state || {}).theme;
    return theme || THEME_CONFIG.defaultTheme;
  } catch {
    return THEME_CONFIG.defaultTheme;
  }
}

const useThemeStore = defineStore("theme", {
  state: () => ({ theme: typeof localStorage !== "undefined" ? readPersistedTheme() : THEME_CONFIG.defaultTheme }),
  actions: {
    setTheme(theme) {
      this.theme = theme;
      persistTheme(theme);
      applyTheme(theme);
    },
    toggleTheme() {
      const newTheme = this.theme === "dark" ? "light" : "dark";
      this.setTheme(newTheme);
    },
    initTheme() {
      applyTheme(this.theme);
    },
  },
});

export default useThemeStore;
export { THEME_CONFIG };
