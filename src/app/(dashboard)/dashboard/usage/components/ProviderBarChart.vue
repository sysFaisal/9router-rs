<!-- ponytail: port visual dari 9router usage/components/ProviderBarChart.js. Asal memakai recharts BarChart — di sini diganti div/grid CSS setara (tanpa library chart baru) agar bar mengisi kolom responsif; toggle Tokens/Requests lokal dipertahankan. Nama provider dari prop `providerNames` (id -> nama), fallback id apa adanya. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import { fmtCompactTokens } from "./tokenDisplay.vue";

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
      id,
      name: names[id] || id,
      promptTokens: data.promptTokens || 0,
      completionTokens: data.completionTokens || 0,
      tokens: (data.promptTokens || 0) + (data.completionTokens || 0),
      requests: data.requests || 0,
    }))
    .filter((d) => d[viewMode.value] > 0)
    .sort((a, b) => b[viewMode.value] - a[viewMode.value]);
});

const fmt = computed(() => (viewMode.value === "tokens" ? fmtCompactTokens : String));
const label = computed(() => (viewMode.value === "tokens" ? "Tokens" : "Requests"));
const maxValue = computed(() => Math.max(1, ...chartData.value.map((d) => d[viewMode.value])));

// gridline 0/50/100% seperti recharts CartesianGrid horizontal + YAxis.
const ticks = [0, 0.5, 1];

const trunc = (v, max = 14) => (v && v.length > max ? v.slice(0, max) + "…" : v || "");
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
    <div v-else class="flex min-w-0 gap-2">
      <div class="relative h-44 w-10 shrink-0" aria-hidden="true">
        <span
          v-for="f in ticks"
          :key="f"
          class="absolute right-0 -translate-y-1/2 text-[10px] tabular-nums text-text-muted/60"
          :style="{ top: `${(1 - f) * 100}%` }"
        >{{ fmt(maxValue * f) }}</span>
      </div>
      <div class="relative min-w-0 flex-1">
        <div class="absolute inset-0" aria-hidden="true">
          <div
            v-for="f in ticks"
            :key="f"
            class="absolute inset-x-0 border-t border-dashed border-border/60"
            :style="{ top: `${(1 - f) * 100}%`, opacity: 0.6 }"
          />
        </div>
        <div class="relative flex h-44 items-end gap-2 px-1">
          <div
            v-for="(d, i) in chartData"
            :key="d.id"
            class="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1"
            :title="`${d.name}: ${fmt(d[viewMode])} ${label}`"
          >
            <span class="text-[11px] font-medium tabular-nums text-text-muted">{{ fmt(d[viewMode]) }}</span>
            <!-- ponytail: wrapper flex-1 + bar absolut agar % tinggi punya referensi pasti (kolom flex tanpa tinggi membuat bar colaps) -->
            <div class="relative w-full flex-1">
              <div
                class="absolute bottom-0 left-1/2 w-full max-w-16 -translate-x-1/2 rounded-t-[4px]"
                :style="{
                  height: `${Math.max(2, (d[viewMode] / maxValue) * 100)}%`,
                  backgroundColor: COLORS[i % COLORS.length],
                  opacity: 0.85,
                }"
              />
            </div>
          </div>
        </div>
        <div class="relative mt-1 flex gap-2 px-1">
          <span
            v-for="d in chartData"
            :key="`${d.id}-label`"
            class="min-w-0 flex-1 truncate text-center text-[10px] text-text-muted/70"
            :title="d.name"
          >{{ trunc(d.name) }}</span>
        </div>
      </div>
    </div>
  </Card>
</template>
