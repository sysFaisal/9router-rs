// ponytail: port 1:1 dari 9router src/store/settingsStore.js (Zustand -> Pinia; mode statis tanpa jaringan).
import { defineStore } from "pinia";

const useSettingsStore = defineStore("settings", {
  state: () => ({ settings: null, loading: false, error: null, lastFetched: 0 }),
  actions: {
    invalidate() { this.lastFetched = 0; },
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    fetchSettings() { return Promise.resolve(this.settings); },
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    patchSettings() { return Promise.resolve(null); },
  },
});

export default useSettingsStore;
