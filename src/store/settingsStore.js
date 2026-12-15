// Pinia port of settings store. Settings nyata dari GET /api/settings;
// PATCH /api/settings. Error dilempar apa adanya dari server.
import { defineStore } from "pinia";

const useSettingsStore = defineStore("settings", {
  state: () => ({ settings: null, loading: false, error: null, lastFetched: 0 }),
  actions: {
    invalidate() { this.lastFetched = 0; },
    async fetchSettings(force = false) {
      if (!force && this.settings && Date.now() - this.lastFetched < 30000) return this.settings;
      this.loading = true;
      this.error = null;
      try {
        const res = await fetch("/api/settings", { credentials: "same-origin" });
        const data = await res.json().catch(() => null);
        if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
        this.settings = data;
        this.lastFetched = Date.now();
        return data;
      } catch (e) {
        this.error = e?.message || "Failed to load settings";
        throw e;
      } finally {
        this.loading = false;
      }
    },
    async patchSettings(patch) {
      const res = await fetch("/api/settings", {
        method: "PATCH",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch || {}),
      });
      const data = await res.json().catch(() => null);
      if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
      if (data && typeof data === "object" && !Array.isArray(data)) {
        this.settings = { ...(this.settings || {}), ...data };
      }
      this.lastFetched = Date.now();
      return data;
    },
  },
});

export default useSettingsStore;
