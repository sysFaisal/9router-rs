// ponytail: port 1:1 dari 9router src/store/userStore.js (Zustand -> Pinia).
// File .js baru untuk frontend (pengecualian) — stub .rs dibiarkan.
import { defineStore } from "pinia";

const useUserStore = defineStore("user", {
  state: () => ({ user: null, loading: false, error: null }),
  actions: {
    setUser(user) { this.user = user; },
    clearUser() { this.user = null; },
    setLoading(loading) { this.loading = loading; },
    setError(error) { this.error = error; },
  },
});

export default useUserStore;
