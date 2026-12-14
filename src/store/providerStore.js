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
    // ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
    async fetchProviders() {},
  },
});

export default useProviderStore;
