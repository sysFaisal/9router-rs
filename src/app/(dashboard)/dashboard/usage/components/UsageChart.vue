<!-- ponytail: port 1:1 dari 9router usage/components/UsageChart.js (recharts AreaChart). Render diganti vue-echarts dengan option meniru recharts asal (grid dashed, tooltip hover, gradasi area, dot saat hover); data tetap GET /api/usage/chart nyata per props.period (gagal -> error apa adanya), atau props.data bila caller meneruskannya. Toggle Tokens/Requests/Cost lokal dipertahankan. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import * as echarts from "echarts/core";
import { LineChart } from "echarts/charts";
import { GridComponent, TooltipComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import VChart from "vue-echarts";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";
import { useChartThemeColors } from "./chartTheme";

const tc = useChartThemeColors();

echarts.use([LineChart, GridComponent, TooltipComponent, CanvasRenderer]);

const fmtCost = (n) => `$${(n || 0).toFixed(4)}`;
const fmtRequests = (n) => String(n || 0);

// ponytail: data dari GET /api/usage/chart nyata (atau props.data caller); tanpa keduanya kosong jujur.
const props = defineProps({
  period: { type: String, default: "7d" },
  // ponytail: caller berbasis props boleh meneruskan data.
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
const fetchedChart = ref(null);
const chartError = ref("");
const chartSeq = ref(0);

async function loadChart() {
  const seq = ++chartSeq.value;
  const p = props.period;
  try {
    chartError.value = "";
    const res = await fetch(`/api/usage/chart?period=${encodeURIComponent(p)}`, { credentials: "same-origin" });
    const raw = await res.json().catch(() => null);
    if (!res.ok) { if (seq === chartSeq.value) { fetchedChart.value = []; chartError.value = raw?.error ? String(raw.error) : `HTTP ${res.status}`; } return; }
    if (!Array.isArray(raw) || seq !== chartSeq.value) return;
    const v = raw;
    fetchedChart.value = v.map((r) => ({
      label: typeof r.label === "string" ? r.label : "",
      tokens: Number(r.tokens) || 0,
      requests: Number(r.requests) || 0,
      cost: Number(r.cost) || 0,
    }));
  } catch (e) {
    if (seq === chartSeq.value) { fetchedChart.value = []; chartError.value = e?.message || "Failed to load chart"; }
  }
}
onMounted(loadChart);
watch(() => props.period, loadChart);

const chartData = computed(() => props.data ?? fetchedChart.value ?? []);
const cfg = computed(() => VIEW_CONFIG[viewMode.value]);
const hasData = computed(() => chartData.value.some((d) => (d[cfg.value.dataKey] || 0) > 0));


const option = computed(() => {
  const c = cfg.value;
  const labels = chartData.value.map((d) => d.label);
  const values = chartData.value.map((d) => d[c.dataKey] || 0);
  return {
    animation: false,
    grid: { left: 4, right: 8, top: 8, bottom: 0, containLabel: true },
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: tc.value.border, type: "dashed" } },
      backgroundColor: tc.value.surface,
      borderColor: tc.value.border,
      borderWidth: 1,
      borderRadius: 12,
      textStyle: { color: tc.value.textMain, fontSize: 12 },
      formatter: (params) => {
        const p = params[0];
        return `${p.axisValue} · ${c.label}: ${c.formatter(p.value)}`;
      },
    },
    xAxis: {
      type: "category",
      data: labels,
      boundaryGap: false,
      axisLine: { show: false },
      axisTick: { show: false },
      axisLabel: {
        color: tc.value.textMuted,
        fontSize: 10,
        // ponytail: recharts interval="preserveStartEnd" meniru dengan sampling manual tiap ceil(n/12).
        interval: (i) => i === 0 || i === labels.length - 1 || i % Math.ceil(labels.length / 12) === 0,
      },
    },
    yAxis: {
      type: "value",
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: tc.value.border, type: "dashed", opacity: 0.6 } },
      axisLabel: {
        color: tc.value.textMuted,
        fontSize: 10,
        formatter: (v) => c.formatter(v),
      },
    },
    series: [
      {
        name: c.label,
        type: "line",
        data: values,
        smooth: true,
        symbol: "circle",
        symbolSize: 8,
        showSymbol: false,
        lineStyle: { color: c.color, width: 2 },
        itemStyle: { color: c.color, opacity: 0 },
        emphasis: { focus: "series", itemStyle: { opacity: 1, borderColor: "#fff", borderWidth: 1.5 } },
        areaStyle: {
          color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [
            { offset: 0, color: c.color + "40" },
            { offset: 1, color: c.color + "00" },
          ]),
        },
      },
    ],
  };
});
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

    <div v-if="chartError" role="alert" class="h-48 flex items-center justify-center text-sm text-red-500">{{ chartError }}</div>
    <div v-else-if="!hasData" class="h-48 flex items-center justify-center text-text-muted text-sm">No data for this period</div>
    <VChart v-else :option="option" autoresize style="height: 220px" />
  </Card>
</template>
