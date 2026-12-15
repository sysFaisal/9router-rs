// ponytail: port 1:1 dari 9router src/store/providerStore.js (Zustand -> Pinia; mode statis tanpa jaringan).
import { defineStore } from "pinia";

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
    async fetchProviders() {
      this.loading = true;
      this.error = null;
      try {
        const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
        const data = await res.json().catch(() => null);
        if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
        if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
        this.providers = data.providers.filter((p) => p && String(p.id || "").trim());
        this.lastFetched = Date.now();
        return this.providers;
      } catch (e) {
        this.error = e?.message || "Failed to load providers";
        throw e;
      } finally {
        this.loading = false;
      }
    },
  },
});

export default useProviderStore;
