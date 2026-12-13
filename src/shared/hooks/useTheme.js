// ponytail: port dari 9router src/shared/hooks/useTheme.js (useSyncExternalStore -> matchMedia listener + Pinia).
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { storeToRefs } from "pinia";
import useThemeStore from "@/store/themeStore.js";

export function useTheme() {
  const store = useThemeStore();
  const { theme } = storeToRefs(store);
  const systemPrefersDark = ref(
    typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)").matches : false,
  );

  function onMediaChange(event) {
    systemPrefersDark.value = event.matches;
    if (theme.value === "system") store.initTheme();
  }

  onMounted(() => {
    store.initTheme();
    window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", onMediaChange);
  });
  onBeforeUnmount(() => {
    window.matchMedia("(prefers-color-scheme: dark)").removeEventListener("change", onMediaChange);
  });

  const isDark = computed(() => theme.value === "dark" || (theme.value === "system" && systemPrefersDark.value));

  return { theme, setTheme: store.setTheme, toggleTheme: store.toggleTheme, isDark };
}
