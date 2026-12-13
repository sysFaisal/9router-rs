// ponytail: port 1:1 dari 9router src/store/headerSearchStore.js (Zustand -> Pinia).
import { defineStore } from "pinia";

export const useHeaderSearchStore = defineStore("headerSearch", {
  state: () => ({ query: "", placeholder: "", visible: false }),
  actions: {
    setQuery(query) { this.query = query; },
    register(placeholder = "Search...") {
      this.visible = true;
      this.placeholder = placeholder;
      this.query = "";
    },
    unregister() { this.visible = false; this.placeholder = ""; this.query = ""; },
  },
});

export default useHeaderSearchStore;
