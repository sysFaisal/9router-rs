// ponytail: port 1:1 dari 9router src/store/providerStore.js (Zustand -> Pinia; fetch relatif /api/providers).
import { defineStore } from "pinia";

const CLIENT_STORE_TTL_MS = 60000;

const useProviderStore = defineStore("provider", {
  state: () => ({ providers: [], loading: false, error: null, lastFetched: 0 }),
  actions: {
    setProviders(providers) { this.providers = providers; this.lastFetched = Date.now(); },
    addProvider(provider) { this.providers = [provider, ...this.providers]; },
    updateProvider(id, updates) {
      this.providers = this.providers.map((p) => (p._id === id ? { ...p, ...updates } : p));
    },
    removeProvider(id) { this.providers = this.providers.filter((p) => p._id !== id); },
    invalidate() { this.lastFetched = 0; },
    setLoading(loading) { this.loading = loading; },
    setError(error) { this.error = error; },
    // Skips network when cache is fresh (< CLIENT_STORE_TTL_MS). Pass {force:true} to override.
    async fetchProviders({ force = false } = {}) {
      if (!force && this.providers.length > 0 && Date.now() - this.lastFetched < CLIENT_STORE_TTL_MS) return;
      this.loading = true;
      this.error = null;
      try {
        const response = await fetch("/api/providers");
        const data = await response.json();
        if (response.ok) {
          this.providers = data.connections || data.providers || [];
          this.loading = false;
          this.lastFetched = Date.now();
        } else {
          this.error = data.error;
          this.loading = false;
        }
      } catch {
        this.error = "Failed to fetch providers";
        this.loading = false;
      }
    },
  },
});

export default useProviderStore;
