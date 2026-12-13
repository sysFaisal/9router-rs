// ponytail: port 1:1 dari 9router src/store/settingsStore.js (Zustand -> Pinia; fetch relatif /api/settings).
import { defineStore } from "pinia";

const CLIENT_STORE_TTL_MS = 60000;
let inFlightSettingsPromise = null;

const useSettingsStore = defineStore("settings", {
  state: () => ({ settings: null, loading: false, error: null, lastFetched: 0 }),
  actions: {
    invalidate() { this.lastFetched = 0; },
    fetchSettings({ force = false } = {}) {
      if (!force && this.settings && Date.now() - this.lastFetched < CLIENT_STORE_TTL_MS) {
        return Promise.resolve(this.settings);
      }
      if (inFlightSettingsPromise) return inFlightSettingsPromise;
      this.loading = true;
      this.error = null;
      inFlightSettingsPromise = (async () => {
        try {
          const res = await fetch("/api/settings");
          const data = await res.json();
          if (res.ok) {
            this.settings = data;
            this.loading = false;
            this.lastFetched = Date.now();
            return data;
          }
          this.error = data.error;
          this.loading = false;
        } catch {
          this.error = "Failed to fetch settings";
          this.loading = false;
        } finally {
          inFlightSettingsPromise = null;
        }
        return null;
      })();
      return inFlightSettingsPromise;
    },
    async patchSettings(patch) {
      try {
        const res = await fetch("/api/settings", {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(patch),
        });
        if (!res.ok) return null;
        const updated = await res.json();
        // Merge, not replace: PATCH response omits GET-only fields (e.g. hasPassword)
        this.settings = { ...this.settings, ...updated };
        this.lastFetched = Date.now();
        return updated;
      } catch {
        return null;
      }
    },
  },
});

export default useSettingsStore;
