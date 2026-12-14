<!-- ponytail: port visual 1:1 dari 9router usage/components/TopModelsChart.js. Asal memakai recharts layout vertical — di slice statis diganti SVG/CSS setara (tanpa library chart baru); toggle Tokens/Requests lokal dipertahankan. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";

const COLORS = ["#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6"];
const truncate = (s, max = 16) => (s && s.length > max ? s.slice(0, max) + "…" : s || "");

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewByModel = {
  a: { rawModel: "claude-sonnet-4-5", promptTokens: 1820000, completionTokens: 441000, requests: 612 },
  b: { rawModel: "gpt-5-codex", promptTokens: 1260000, completionTokens: 358000, requests: 489 },
  c: { rawModel: "gemini-2.5-pro", promptTokens: 940000, completionTokens: 287000, requests: 356 },
  d: { rawModel: "deepseek-v4-flash", promptTokens: 612000, completionTokens: 173000, requests: 274 },
  e: { rawModel: "qwen3-coder-480b", promptTokens: 388000, completionTokens: 118000, requests: 193 },
};

const props = defineProps({
  byModel: { type: Object, default: null },
});

const viewMode = ref("tokens");
const hoverIndex = ref(-1);

const chartData = computed(() => {
  const src = props.byModel ?? previewByModel;
  if (!src) return [];
  return Object.values(src)
    .map((data) => ({
      name: truncate(data.rawModel || "Unknown"),
      tokens: (data.promptTokens || 0) + (data.completionTokens || 0),
      requests: data.requests || 0,
    }))
    .filter((d) => d[viewMode.value] > 0)
    .sort((a, b) => b[viewMode.value] - a[viewMode.value])
    .slice(0, 5);
});

const fmt = computed(() => (viewMode.value === "tokens" ? fmtCompactTokens : String));
const label = computed(() => (viewMode.value === "tokens" ? "Tokens" : "Requests"));
const maxValue = computed(() => Math.max(1, ...chartData.value.map((d) => d[viewMode.value])));
</script>

<template>
  <Card class-name="flex min-w-0 flex-col gap-3 p-3 sm:p-4">
    <div class="flex items-center justify-between gap-2">
      <span class="text-sm font-semibold text-text-muted uppercase tracking-wide">Top Models</span>
      <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1">
        <button
          type="button"
          :aria-pressed="viewMode === 'tokens'"
          class="px-2.5 py-0.5 rounded-full text-xs font-medium transition-colors"
          :class="viewMode === 'tokens' ? 'bg-[#e56a4a] text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2'"
          @click="viewMode = 'tokens'"
        >Tokens</button>
        <button
          type="button"
          :aria-pressed="viewMode === 'requests'"
          class="px-2.5 py-0.5 rounded-full text-xs font-medium transition-colors"
          :class="viewMode === 'requests' ? 'bg-[#e56a4a] text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2'"
          @click="viewMode = 'requests'"
        >Requests</button>
      </div>
    </div>

    <div v-if="!chartData.length" class="h-44 flex items-center justify-center text-text-muted text-sm">No model usage yet</div>
    <div v-else class="relative flex flex-col gap-2 py-1" @mouseleave="hoverIndex = -1">
      <div
        v-for="(d, i) in chartData"
        :key="d.name"
        class="flex items-center gap-2"
        @mouseenter="hoverIndex = i"
      >
        <span class="w-[110px] shrink-0 truncate text-[10px] text-text-muted" :title="d.name">{{ d.name }}</span>
        <div class="h-7 min-w-0 flex-1">
          <div
            class="flex h-full items-center rounded-r-[4px] px-1.5 text-[10px] font-medium tabular-nums text-white"
            :style="{ width: `${Math.max(4, (d[viewMode] / maxValue) * 100)}%`, backgroundColor: COLORS[i % COLORS.length], opacity: 0.85 }"
            :title="`${d.name}: ${fmt(d[viewMode])} ${label}`"
          >
            {{ fmt(d[viewMode]) }}
          </div>
        </div>
      </div>
      <div
        v-if="hoverIndex >= 0 && chartData[hoverIndex]"
        class="pointer-events-none absolute top-0 right-2 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg"
        :style="{ backgroundColor: 'var(--color-surface)', borderColor: 'var(--color-border)', color: 'var(--color-text-main)' }"
      >
        <span class="font-medium">{{ chartData[hoverIndex].name }}</span>
        <span class="text-text-muted"> · {{ label }}: </span>
        <span class="tabular-nums font-semibold">{{ fmt(chartData[hoverIndex][viewMode]) }}</span>
      </div>
    </div>
  </Card>
</template>
