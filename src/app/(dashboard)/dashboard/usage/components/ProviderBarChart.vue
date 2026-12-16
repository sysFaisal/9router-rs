<!-- ponytail: port 1:1 dari 9router usage/components/ProviderBarChart.js (recharts BarChart). Render diganti vue-echarts dengan option meniru recharts asal (grid dashed horizontal, tick formatter truncate 10 char, YAxis width 50, Tooltip style, Bar radius [4,4,0,0] maxBarSize 48, warna urut COLORS, height 180). Nama provider dari prop providerNames (id -> nama, dari nodeNames backend), fallback id apa adanya. Toggle Tokens/Requests lokal dipertahankan. -->
<script setup>
import { computed, ref } from "vue";
import * as echarts from "echarts/core";
import { BarChart } from "echarts/charts";
import { GridComponent, TooltipComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import VChart from "vue-echarts";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";
import { useChartThemeColors } from "./chartTheme";

const tc = useChartThemeColors();

echarts.use([BarChart, GridComponent, TooltipComponent, CanvasRenderer]);

const COLORS = ["#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6", "#06b6d4", "#10b981", "#f97316"];

// ponytail: data hanya dari props (parent fetch /api/usage/stats); tanpa props kosong jujur.
const props = defineProps({
  byProvider: { type: Object, default: null },
  providerNames: { type: Object, default: null },
});

const viewMode = ref("tokens");

const chartData = computed(() => {
  const src = props.byProvider;
  if (!src) return [];
  const names = props.providerNames || {};
  return Object.entries(src)
    .map(([id, data]) => ({
      name: names[id] || id,
      tokens: (data.promptTokens || 0) + (data.completionTokens || 0),
      requests: data.requests || 0,
    }))
    .filter((d) => d[viewMode.value] > 0)
    .sort((a, b) => b[viewMode.value] - a[viewMode.value]);
});

const fmt = computed(() => (viewMode.value === "tokens" ? fmtCompactTokens : String));
const label = computed(() => (viewMode.value === "tokens" ? "Tokens" : "Requests"));


const option = computed(() => ({
  animation: false,
  grid: { left: 0, right: 8, top: 8, bottom: 4, containLabel: true },
  tooltip: {
    trigger: "axis",
    axisPointer: { type: "shadow", shadowStyle: { color: "transparent" } },
    backgroundColor: tc.value.surface,
    borderColor: tc.value.border,
    borderWidth: 1,
    borderRadius: 12,
    textStyle: { color: tc.value.textMain, fontSize: 12 },
    formatter: (params) => {
      const p = params[0];
      return `${p.name} · ${label.value}: ${fmt.value(p.value)}`;
    },
  },
  xAxis: {
    type: "category",
    data: chartData.value.map((d) => d.name),
    axisLine: { show: false },
    axisTick: { show: false },
    axisLabel: {
      color: tc.value.textMuted,
      fontSize: 10,
      interval: 0,
      formatter: (v) => (v && v.length > 10 ? v.slice(0, 10) + "…" : v),
    },
  },
  yAxis: {
    type: "value",
    width: 50,
    axisLine: { show: false },
    axisTick: { show: false },
    splitLine: { show: true, lineStyle: { color: tc.value.border, type: "dashed", opacity: 0.6 } },
    axisLabel: {
      color: tc.value.textMuted,
      fontSize: 10,
      formatter: (v) => fmt.value(v),
    },
  },
  series: [
    {
      name: label.value,
      type: "bar",
      data: chartData.value.map((d, i) => ({
        value: d[viewMode.value],
        itemStyle: { color: COLORS[i % COLORS.length] + "D9", borderRadius: [4, 4, 0, 0] },
      })),
      barMaxWidth: 48,
    },
  ],
}));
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

    <div v-if="!chartData.length" class="h-[180px] flex items-center justify-center text-text-muted text-sm">No provider usage yet</div>
    <VChart v-else :option="option" autoresize style="height: 180px" />
  </Card>
</template>
