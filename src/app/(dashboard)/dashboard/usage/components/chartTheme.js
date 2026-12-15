// ponytail: warna tema chart ECharts (canvas tidak bisa memakai var(--color-*) langsung seperti SVG recharts asal). Singleton ref yang diperbarui saat class/style <html> berubah (toggle dark mode), fallback mengikuti tema gelap globals.css.
import { ref } from "vue";

const FALLBACKS = {
  surface: "#262626",
  border: "#333333",
  textMain: "#ededed",
  textMuted: "#9ca3af",
};

function readColors() {
  if (typeof window === "undefined") return { ...FALLBACKS };
  const cs = getComputedStyle(document.documentElement);
  const pick = (name, fb) => cs.getPropertyValue(name).trim() || fb;
  return {
    surface: pick("--color-surface", FALLBACKS.surface),
    border: pick("--color-border", FALLBACKS.border),
    textMain: pick("--color-text-main", FALLBACKS.textMain),
    textMuted: pick("--color-text-muted", FALLBACKS.textMuted),
  };
}

const colors = ref(readColors());
let started = false;

export function useChartThemeColors() {
  if (typeof window !== "undefined") {
    colors.value = readColors();
    if (!started) {
      started = true;
      const obs = new MutationObserver(() => {
        colors.value = readColors();
      });
      obs.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "style"] });
    }
  }
  return colors;
}
