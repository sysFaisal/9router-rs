<!-- ponytail: port visual 1:1 dari 9router usage/components/ProviderBarChart.js. Asal memakai recharts — di slice statis diganti SVG/CSS setara (tanpa library chart baru); toggle Tokens/Requests lokal dipertahankan. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";

const COLORS = ["#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6", "#06b6d4", "#10b981", "#f97316"];

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewByProvider = {
  claude: { promptTokens: 3210000, completionTokens: 842000, requests: 1642 },
  codex: { promptTokens: 2140000, completionTokens: 618000, requests: 1187 },
  gemini: { promptTokens: 1210000, completionTokens: 402000, requests: 764 },
  kiro: { promptTokens: 680000, completionTokens: 211000, requests: 402 },
  qwen: { promptTokens: 390000, completionTokens: 126000, requests: 238 },
};

const props = defineProps({
  byProvider: { type: Object, default: null },
});

const viewMode = ref("tokens");
const hoverIndex = ref(-1);

const chartData = computed(() => {
  const src = props.byProvider ?? previewByProvider;
  if (!src) return [];
  return Object.entries(src)
    .map(([id, data]) => ({
      name: id,
      tokens: (data.promptTokens || 0) + (data.completionTokens || 0),
      requests: data.requests || 0,
    }))
    .filter((d) => d[viewMode.value] > 0)
    .sort((a, b) => b[viewMode.value] - a[viewMode.value]);
});

const fmt = computed(() => (viewMode.value === "tokens" ? fmtCompactTokens : String));
const label = computed(() => (viewMode.value === "tokens" ? "Tokens" : "Requests"));
const maxValue = computed(() => Math.max(1, ...chartData.value.map((d) => d[viewMode.value])));

const W = 720;
const H = 180;
const PAD_L = 52;
const PAD_R = 8;
const PAD_T = 8;
const PAD_B = 26;

function barX(i) {
  const n = chartData.value.length;
  const slot = (W - PAD_L - PAD_R) / Math.max(1, n);
  const w = Math.min(48, slot * 0.62);
  return PAD_L + i * slot + (slot - w) / 2;
}
function barWidth() {
  const n = chartData.value.length;
  const slot = (W - PAD_L - PAD_R) / Math.max(1, n);
  return Math.min(48, slot * 0.62);
}
function barH(v) {
  return ((v || 0) / maxValue.value) * (H - PAD_T - PAD_B);
}

const yTicks = computed(() => [0, 0.5, 1].map((f) => ({
  y: PAD_T + (1 - f) * (H - PAD_T - PAD_B),
  label: fmt.value(maxValue.value * f),
})));

const trunc = (v) => (v.length > 10 ? v.slice(0, 10) + "…" : v);
</script>

<template>
  <Card class-name="flex min-w-0 flex-col gap-3 p-3 sm:p-4">
    <div class="flex items-center justify-between gap-2">
      <span class="text-sm font-semibold text-text-muted uppercase tracking-wide">By Provider</span>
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

    <div v-if="!chartData.length" class="h-44 flex items-center justify-center text-text-muted text-sm">No provider usage yet</div>
    <div v-else class="relative">
      <svg
        :viewBox="`0 0 ${W} ${H}`"
        class="block h-[180px] w-full text-text-muted"
        role="img"
        aria-label="Usage by provider chart"
        @mouseleave="hoverIndex = -1"
      >
        <g v-for="(t, ti) in yTicks" :key="ti">
          <line :x1="PAD_L" :x2="W - PAD_R" :y1="t.y" :y2="t.y" stroke="var(--color-border)" stroke-dasharray="3 3" stroke-opacity="0.6" />
          <text :x="PAD_L - 8" :y="t.y + 3" text-anchor="end" font-size="10" fill="currentColor" fill-opacity="0.5">{{ t.label }}</text>
        </g>
        <template v-for="(d, i) in chartData" :key="d.name">
          <rect
            :x="barX(i)"
            :y="H - PAD_B - barH(d[viewMode])"
            :width="barWidth()"
            :height="barH(d[viewMode])"
            rx="4"
            :fill="COLORS[i % COLORS.length]"
            fill-opacity="0.85"
            @mouseenter="hoverIndex = i"
          >
            <title>{{ d.name }}: {{ fmt(d[viewMode]) }} {{ label }}</title>
          </rect>
          <text
            :x="barX(i) + barWidth() / 2"
            :y="H - PAD_B + 14"
            text-anchor="middle"
            font-size="10"
            fill="currentColor"
            fill-opacity="0.6"
          >{{ trunc(d.name) }}</text>
        </template>
      </svg>
      <div
        v-if="hoverIndex >= 0 && chartData[hoverIndex]"
        class="pointer-events-none absolute top-1 right-2 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg"
        :style="{ backgroundColor: 'var(--color-surface)', borderColor: 'var(--color-border)', color: 'var(--color-text-main)' }"
      >
        <span class="font-medium">{{ chartData[hoverIndex].name }}</span>
        <span class="text-text-muted"> · {{ label }}: </span>
        <span class="tabular-nums font-semibold">{{ fmt(chartData[hoverIndex][viewMode]) }}</span>
      </div>
    </div>
  </Card>
</template>
