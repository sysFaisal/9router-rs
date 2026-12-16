<!-- ponytail: port 1:1 dari 9router usage/components/TopModelsChart.js (recharts BarChart layout vertical). Render diganti vue-echarts dengan option meniru recharts asal (grid dashed vertikal, YAxis width 110 truncate 16 char, margin right 40, Tooltip style, Bar radius [0,4,4,0] maxBarSize 28, warna urut COLORS, height 180, slice 5). Toggle Tokens/Requests lokal dipertahankan. -->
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

const COLORS = ["#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6"];

const truncate = (s, max = 16) => (s && s.length > max ? s.slice(0, max) + "…" : s || "");

// ponytail: data hanya dari props (parent fetch /api/usage/stats); tanpa props kosong jujur.
const props = defineProps({
  byModel: { type: Object, default: null },
});

const viewMode = ref("tokens");

const chartData = computed(() => {
  const src = props.byModel;
  if (!src) return [];
  return Object.values(src)
    .map((data) => ({
      name: data.rawModel || "Unknown",
      tokens: (data.promptTokens || 0) + (data.completionTokens || 0),
      requests: data.requests || 0,
    }))
    .filter((d) => d[viewMode.value] > 0)
    .sort((a, b) => b[viewMode.value] - a[viewMode.value])
    .slice(0, 5);
});

const fmt = computed(() => (viewMode.value === "tokens" ? fmtCompactTokens : String));
const label = computed(() => (viewMode.value === "tokens" ? "Tokens" : "Requests"));


const option = computed(() => {
  // ponytail: ECharts kategori vertikal menggambar dari bawah; recharts dari atas, jadi data dibalik agar urutan sama.
  const rows = [...chartData.value].reverse();
  return {
    animation: false,
    grid: { left: 4, right: 40, top: 4, bottom: 4, containLabel: true },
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
      type: "value",
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: tc.value.border, type: "dashed", opacity: 0.6 } },
      axisLabel: {
        color: tc.value.textMuted,
        fontSize: 10,
        formatter: (v) => fmt.value(v),
      },
    },
    yAxis: {
      type: "category",
      data: rows.map((d) => d.name),
      width: 110,
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: {
        color: tc.value.textMuted,
        fontSize: 10,
        formatter: (v) => truncate(v, 16),
      },
    },
    series: [
      {
        name: label.value,
        type: "bar",
        data: rows.map((d, i) => ({
          value: d[viewMode.value],
          itemStyle: { color: COLORS[(rows.length - 1 - i) % COLORS.length] + "D9", borderRadius: [0, 4, 4, 0] },
        })),
        barMaxWidth: 28,
      },
    ],
  };
});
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

    <div v-if="!chartData.length" class="h-[180px] flex items-center justify-center text-text-muted text-sm">No model usage yet</div>
    <VChart v-else :option="option" autoresize style="height: 180px" />
  </Card>
</template>
