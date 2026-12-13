// ponytail: port 1:1 dari 9router src/store/headerFilterStore.js (Zustand -> Pinia).
import { defineStore } from "pinia";

export const useHeaderFilterStore = defineStore("headerFilter", {
  state: () => ({ options: [], value: "", visible: false }),
  actions: {
    setValue(value) { this.value = value; },
    register(options = [], value = "") {
      this.visible = options.length > 0;
      this.options = options;
      this.value = value;
    },
    unregister() { this.visible = false; this.options = []; this.value = ""; },
  },
});

export default useHeaderFilterStore;
