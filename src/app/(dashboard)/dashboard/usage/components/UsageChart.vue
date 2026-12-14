<!-- ponytail: port visual 1:1 dari 9router usage/components/UsageChart.js. Asal memakai recharts + fetch /api/usage/chart — recharts diganti SVG area sepadan (tanpa library chart baru); data kini dari GET /api/usage/chart nyata per props.period (pola usage.rs Leptos, gagal pertahankan preview/terakhir) kecuali caller meneruskan props.data; toggle Tokens/Requests/Cost lokal dipertahankan. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";

const fmtCost = (n) => `$${(n || 0).toFixed(4)}`;
const fmtRequests = (n) => String(n || 0);

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewChartData = [
  { label: "00:00", tokens: 184000, requests: 96, cost: 0.42 },
  { label: "02:00", tokens: 132000, requests: 71, cost: 0.31 },
  { label: "04:00", tokens: 98000, requests: 54, cost: 0.23 },
  { label: "06:00", tokens: 156000, requests: 83, cost: 0.36 },
  { label: "08:00", tokens: 342000, requests: 178, cost: 0.79 },
  { label: "10:00", tokens: 518000, requests: 264, cost: 1.18 },
  { label: "12:00", tokens: 476000, requests: 241, cost: 1.09 },
  { label: "14:00", tokens: 559000, requests: 289, cost: 1.27 },
  { label: "16:00", tokens: 623000, requests: 317, cost: 1.41 },
  { label: "18:00", tokens: 498000, requests: 255, cost: 1.13 },
  { label: "20:00", tokens: 387000, requests: 197, cost: 0.88 },
  { label: "22:00", tokens: 264000, requests: 139, cost: 0.61 },
];

const props = defineProps({
  period: { type: String, default: "7d" },
  // ponytail: caller berbasis props boleh meneruskan data; default = preview lokal di atas.
  data: { type: Array, default: null },
});

const VIEW_MODES = [
  { value: "tokens", label: "Tokens" },
  { value: "requests", label: "Requests" },
  { value: "cost", label: "Cost" },
];

const VIEW_CONFIG = {
  tokens: { dataKey: "tokens", color: "#6366f1", gradId: "gradTokens", formatter: fmtCompactTokens, label: "Tokens" },
  requests: { dataKey: "requests", color: "#14b8a6", gradId: "gradRequests", formatter: fmtRequests, label: "Requests" },
  cost: { dataKey: "cost", color: "#f59e0b", gradId: "gradCost", formatter: fmtCost, label: "Cost" },
};

const viewMode = ref("tokens");
const hoverIndex = ref(-1);
const fetchedChart = ref(null);
const chartSeq = ref(0);

async function loadChart() {
  const seq = ++chartSeq.value;
  const p = props.period;
  try {
    const res = await fetch(`/api/usage/chart?period=${encodeURIComponent(p)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (!Array.isArray(v) || seq !== chartSeq.value) return;
    fetchedChart.value = v.map((r) => ({
      label: typeof r.label === "string" ? r.label : "",
      tokens: Number(r.tokens) || 0,
      requests: Number(r.requests) || 0,
      cost: Number(r.cost) || 0,
    }));
  } catch {
    // ponytail: gagal fetch pertahankan chart terakhir/preview.
  }
}
onMounted(loadChart);
watch(() => props.period, loadChart);

const chartData = computed(() => props.data ?? fetchedChart.value ?? previewChartData);
const cfg = computed(() => VIEW_CONFIG[viewMode.value]);
const hasData = computed(() => chartData.value.some((d) => (d[cfg.value.dataKey] || 0) > 0));

const W = 720;
const H = 220;
const PAD_L = 52;
const PAD_R = 8;
const PAD_T = 8;
const PAD_B = 24;

const maxValue = computed(() => Math.max(1, ...chartData.value.map((d) => d[cfg.value.dataKey] || 0)));

function xAt(i) {
  const n = chartData.value.length;
  if (n <= 1) return PAD_L;
  return PAD_L + (i * (W - PAD_L - PAD_R)) / (n - 1);
}
function yAt(v) {
  return PAD_T + (1 - (v || 0) / maxValue.value) * (H - PAD_T - PAD_B);
}

const linePath = computed(() => {
  const pts = chartData.value.map((d, i) => `${xAt(i).toFixed(1)},${yAt(d[cfg.value.dataKey]).toFixed(1)}`);
  return pts.length ? `M${pts.join(" L")}` : "";
});
const areaPath = computed(() =>
  linePath.value ? `${linePath.value} L${xAt(chartData.value.length - 1).toFixed(1)},${H - PAD_B} L${PAD_L},${H - PAD_B} Z` : "",
);

const yTicks = computed(() => [0, 0.25, 0.5, 0.75, 1].map((f) => ({
  y: PAD_T + (1 - f) * (H - PAD_T - PAD_B),
  label: cfg.value.formatter(maxValue.value * f),
})));

const xLabels = computed(() =>
  chartData.value.map((d, i) => ({ i, x: xAt(i), label: d.label })).filter((_, i) => i % 2 === 0 || i === chartData.value.length - 1),
);

function onHover(i) {
  hoverIndex.value = i;
}
</script>

<template>
  <Card class-name="flex min-w-0 flex-col gap-3 p-3 sm:p-4">
    <div
      class="grid w-full items-center gap-1 rounded-full lg-inset p-1 sm:w-auto sm:self-start"
      :style="{ gridTemplateColumns: `repeat(${VIEW_MODES.length}, minmax(0, 1fr))` }"
    >
      <button
        v-for="m in VIEW_MODES"
        :key="m.value"
        type="button"
        :aria-pressed="viewMode === m.value"
        class="px-3 py-1 rounded-full text-sm font-medium transition-colors"
        :class="viewMode === m.value ? 'bg-[#e56a4a] text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2'"
        @click="viewMode = m.value"
      >
        {{ m.label }}
      </button>
    </div>

    <div v-if="!hasData" class="h-48 flex items-center justify-center text-text-muted text-sm">No data for this period</div>
    <div v-else class="relative">
      <svg
        :viewBox="`0 0 ${W} ${H}`"
        class="block h-[220px] w-full text-text-muted"
        role="img"
        :aria-label="`${cfg.label} chart`"
        @mouseleave="hoverIndex = -1"
      >
        <defs>
          <linearGradient :id="`usage-${cfg.gradId}`" x1="0" y1="0" x2="0" y2="1">
            <stop offset="5%" :stop-color="cfg.color" stop-opacity="0.25" />
            <stop offset="95%" :stop-color="cfg.color" stop-opacity="0" />
          </linearGradient>
        </defs>
        <g v-for="(t, ti) in yTicks" :key="ti">
          <line :x1="PAD_L" :x2="W - PAD_R" :y1="t.y" :y2="t.y" stroke="var(--color-border)" stroke-dasharray="3 3" stroke-opacity="0.6" />
          <text :x="PAD_L - 8" :y="t.y + 3" text-anchor="end" font-size="10" fill="currentColor" fill-opacity="0.5">{{ t.label }}</text>
        </g>
        <path :d="areaPath" :fill="`url(#usage-${cfg.gradId})`" stroke="none" />
        <path :d="linePath" fill="none" :stroke="cfg.color" stroke-width="2" />
        <template v-for="(d, i) in chartData" :key="i">
          <circle
            v-if="hoverIndex >= 0"
            :cx="xAt(hoverIndex)"
            :cy="yAt(chartData[hoverIndex]?.[cfg.dataKey])"
            r="4"
            :fill="cfg.color"
            stroke="#fff"
            stroke-width="1.5"
          />
          <rect
            :x="xAt(i) - 10"
            :y="PAD_T"
            :width="20"
            :height="H - PAD_T - PAD_B"
            fill="transparent"
            @mouseenter="onHover(i)"
          />
        </template>
        <text
          v-for="xl in xLabels"
          :key="xl.i"
          :x="xl.x"
          :y="H - 6"
          text-anchor="middle"
          font-size="10"
          fill="currentColor"
          fill-opacity="0.5"
        >{{ xl.label }}</text>
      </svg>
      <div
        v-if="hoverIndex >= 0 && chartData[hoverIndex]"
        class="pointer-events-none absolute top-1 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg"
        :style="{
          left: `${Math.min(88, Math.max(2, (xAt(hoverIndex) / W) * 100 - 6))}%`,
          backgroundColor: 'var(--color-surface)',
          borderColor: 'var(--color-border)',
          color: 'var(--color-text-main)',
        }"
      >
        <span class="font-medium">{{ chartData[hoverIndex].label }}</span>
        <span class="text-text-muted"> · {{ cfg.label }}: </span>
        <span class="tabular-nums font-semibold">{{ cfg.formatter(chartData[hoverIndex][cfg.dataKey]) }}</span>
      </div>
    </div>
  </Card>
</template>
