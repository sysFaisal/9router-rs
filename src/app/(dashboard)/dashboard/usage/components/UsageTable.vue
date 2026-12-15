<!-- ponytail: port visual 1:1 dari 9router usage/components/UsageTable.js. renderSummaryCells/renderDetailCells asal (fungsi React) menjadi slot Vue `summary-cells`/`detail-cells` yang menerima {group}/{item}; sort/expand lokal dipertahankan (termasuk localStorage expanded state asal), tanpa fetch. Util fmt/fmtCost/fmtTime diekspor untuk orchestrator seperti asal (re-export dari UsageStats). -->
<script setup>
import { computed, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Badge from "@/shared/components/Badge.vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  title: { type: String, default: "" },
  columns: { type: Array, required: true },
  groupedData: { type: Array, required: true },
  tableType: { type: String, required: true },
  sortBy: { type: String, required: true },
  sortOrder: { type: String, required: true },
  viewMode: { type: String, required: true },
  storageKey: { type: String, required: true },
  emptyMessage: { type: String, required: true },
});

const emit = defineEmits(["toggle-sort"]);

const CELL = "px-3 py-2.5";
const FIXED_COL_WIDTHS = { provider: 12, requests: 9, lastUsed: 10 };
const VALUE_COL_WIDTH = 10;

const expanded = ref(new Set());

// Load expanded state from localStorage (asal)
try {
  const saved = typeof localStorage !== "undefined" ? localStorage.getItem(props.storageKey) : null;
  if (saved) expanded.value = new Set(JSON.parse(saved));
} catch (e) {
  console.error(`Failed to load ${props.storageKey}:`, e);
}

// Save expanded state to localStorage (asal)
watch(expanded, (next) => {
  try {
    localStorage.setItem(props.storageKey, JSON.stringify([...next]));
  } catch (e) {
    console.error(`Failed to save ${props.storageKey}:`, e);
  }
});

function toggleGroup(groupKey) {
  const next = new Set(expanded.value);
  if (next.has(groupKey)) next.delete(groupKey);
  else next.add(groupKey);
  expanded.value = next;
}

function onGroupKeydown(event, groupKey) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    toggleGroup(groupKey);
  }
}

const valueColumns = computed(() => {
  if (props.viewMode === "tokens") {
    return [
      { field: "promptTokens", label: "Input" },
      { field: "cachedTokens", label: "Cached" },
      { field: "completionTokens", label: "Output" },
      { field: "totalTokens", label: "Total" },
    ];
  }
  return [
    { field: "promptTokens", label: "Input" },
    { field: "cachedCost", label: "Cached" },
    { field: "completionTokens", label: "Output" },
    { field: "cost", label: "Total" },
  ];
});

const totalColSpan = computed(() => props.columns.length + valueColumns.value.length);

// Percentage widths keep the table inside its frame at any viewport width.
const colWidths = computed(() => {
  const fixedTotal = props.columns.reduce((sum, col) => sum + (FIXED_COL_WIDTHS[col.field] ?? 0), 0);
  const flexible = props.columns.filter((col) => FIXED_COL_WIDTHS[col.field] === undefined);
  const share = flexible.length ? (100 - fixedTotal - VALUE_COL_WIDTH * valueColumns.value.length) / flexible.length : 0;
  return [
    ...props.columns.map((col) => FIXED_COL_WIDTHS[col.field] ?? share),
    ...valueColumns.value.map(() => VALUE_COL_WIDTH),
  ];
});

function onToggleSort(field) {
  emit("toggle-sort", props.tableType, field);
}
</script>

<script>
// ponytail: util asal di-re-export untuk orchestrator (UsageStats asal mengimpor { fmt, fmtTime } dari sini).
export const fmt = (n) => new Intl.NumberFormat().format(n || 0);
export const fmtCost = (n) => `$${(n || 0).toFixed(2)}`;
export function fmtTime(iso) {
  if (!iso) return "Never";
  const diffMins = Math.floor((Date.now() - new Date(iso)) / 60000);
  if (diffMins < 1) return "Just now";
  if (diffMins < 60) return `${diffMins}m ago`;
  if (diffMins < 1440) return `${Math.floor(diffMins / 60)}h ago`;
  return new Date(iso).toLocaleDateString();
}
</script>

<template>
  <Card class-name="overflow-hidden" padding="none">
    <div v-if="title" class="border-b border-border-subtle bg-surface-2/30 px-4 py-3 backdrop-blur-md">
      <h3 class="font-semibold">{{ title }}</h3>
    </div>
    <div class="overflow-x-auto">
      <!-- ponytail: min-width 720px agar 8 kolom tetap terbaca di viewport sempit; wrapper scroll horizontal menggantikan truncasi paksa -->
      <table class="w-full min-w-[720px] table-fixed text-left text-sm tabular-nums [&_td]:truncate [&_th]:overflow-hidden">
        <colgroup>
          <col v-for="(width, index) in colWidths" :key="index" :style="{ width: `${width}%` }" />
        </colgroup>
        <thead class="bg-[var(--lg-pane-tint)] text-[11px] uppercase tracking-wide text-text-muted backdrop-blur-md">
          <tr>
            <th
              v-for="col in columns"
              :key="col.field"
              :aria-sort="sortBy === col.field ? (sortOrder === 'asc' ? 'ascending' : 'descending') : 'none'"
              :class="cn('whitespace-nowrap border-b border-border-subtle px-3 py-2 font-medium', col.align === 'right' && 'text-right')"
            >
              <button
                type="button"
                :class="cn('inline-flex w-full items-center gap-1 whitespace-nowrap rounded-md px-1 py-0.5 transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.06]', col.align === 'right' ? 'justify-end' : 'justify-start')"
                @click="onToggleSort(col.field)"
              >
                {{ col.label }}
                <span v-if="sortBy !== col.field" class="ml-0.5 shrink-0 text-[10px] opacity-25">↕</span>
                <span v-else class="ml-0.5 shrink-0 text-[10px]">{{ sortOrder === "asc" ? "↑" : "↓" }}</span>
              </button>
            </th>
            <th
              v-for="col in valueColumns"
              :key="col.field"
              :aria-sort="sortBy === col.field ? (sortOrder === 'asc' ? 'ascending' : 'descending') : 'none'"
              class="whitespace-nowrap border-b border-border-subtle px-3 py-2 text-right font-medium"
            >
              <button
                type="button"
                class="inline-flex w-full items-center justify-end gap-1 whitespace-nowrap rounded-md px-1 py-0.5 transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.06]"
                @click="onToggleSort(col.field)"
              >
                {{ col.label }}
                <span v-if="sortBy !== col.field" class="ml-0.5 shrink-0 text-[10px] opacity-25">↕</span>
                <span v-else class="ml-0.5 shrink-0 text-[10px]">{{ sortOrder === "asc" ? "↑" : "↓" }}</span>
              </button>
            </th>
          </tr>
        </thead>
        <tbody class="divide-y divide-border-subtle">
          <template v-for="group in groupedData" :key="group.groupKey">
            <!-- Group summary row -->
            <tr
              class="group-summary cursor-pointer transition-colors hover:bg-white/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40 dark:hover:bg-white/[0.04]"
              tabindex="0"
              :aria-expanded="expanded.has(group.groupKey)"
              @click="toggleGroup(group.groupKey)"
              @keydown="onGroupKeydown($event, group.groupKey)"
            >
              <td class="px-3 py-2.5">
                <div class="flex items-center gap-2">
                  <span :class="cn('flex h-6 w-6 shrink-0 items-center justify-center rounded-full lg-inset transition-transform', expanded.has(group.groupKey) && 'rotate-90')">
                    <span class="material-symbols-outlined text-[15px] leading-none text-text-muted">chevron_right</span>
                  </span>
                  <slot name="group-label" :group="group">
                    <span
                      :title="group.groupKey"
                      :class="cn('min-w-0 truncate font-medium transition-colors', group.summary.pending > 0 && 'text-primary')"
                    >{{ group.groupKey }}</span>
                  </slot>
                </div>
              </td>
              <slot name="summary-cells" :group="group" />
              <!-- ValueCells (summary) -->
              <template v-if="viewMode === 'tokens'">
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.promptTokens === undefined ? "—" : fmt(group.summary.promptTokens) }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.cachedTokens ? fmt(group.summary.cachedTokens) : "—" }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.completionTokens === undefined ? "—" : fmt(group.summary.completionTokens) }}</td>
                <td :class="cn(CELL, 'text-right font-semibold')">{{ fmt(group.summary.totalTokens) }}</td>
              </template>
              <template v-else>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.inputCost === undefined ? "—" : fmtCost(group.summary.inputCost) }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.cachedCost ? fmtCost(group.summary.cachedCost) : "—" }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ group.summary.outputCost === undefined ? "—" : fmtCost(group.summary.outputCost) }}</td>
                <td :class="cn(CELL, 'text-right')"><span class="text-[13px] font-semibold text-warning">{{ fmtCost(group.summary.totalCost || group.summary.cost) }}</span></td>
              </template>
            </tr>
            <!-- Detail rows -->
            <tr
              v-for="item in expanded.has(group.groupKey) ? group.items : []"
              :key="`detail-${item.key}`"
              class="group-detail transition-colors hover:bg-white/25 dark:hover:bg-white/[0.03] [&>td:first-child]:pl-11"
            >
              <slot name="detail-cells" :item="item" />
              <!-- ValueCells (detail) -->
              <template v-if="viewMode === 'tokens'">
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ fmt(item.promptTokens) }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ item.cachedTokens ? fmt(item.cachedTokens) : "—" }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ fmt(item.completionTokens) }}</td>
                <td :class="cn(CELL, 'text-right font-semibold')">{{ fmt(item.totalTokens) }}</td>
              </template>
              <template v-else>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ fmtCost(item.inputCost) }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ item.cachedCost ? fmtCost(item.cachedCost) : "—" }}</td>
                <td :class="cn(CELL, 'text-right text-text-muted')">{{ fmtCost(item.outputCost) }}</td>
                <td :class="cn(CELL, 'text-right')"><span class="text-[13px] font-semibold text-warning">{{ fmtCost(item.totalCost || item.cost) }}</span></td>
              </template>
            </tr>
          </template>
          <tr v-if="groupedData.length === 0">
            <td :colspan="totalColSpan" class="px-3 py-8 text-center text-text-muted">{{ emptyMessage }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </Card>
</template>
