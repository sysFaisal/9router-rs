<!-- ponytail: port visual 1:1 dari 9router src/shared/components/UsageStats.js sebagai orchestrator statistik reusable. Fetch/SSE asal dilarang — stats/providers hanya dari props, dengan preview lokal kecil sebagai default. RecentRequests/TimeAgo dan chart sections tampil statis sesuai asal; chart/topology bawaan sub-komponen ikut tampilkan preview lokal mereka. TimeAgo tanpa interval: teks dihitung sekali saat render, bukan live. Period/sort dipertahankan sebagai state lokal (tanpa router). -->
<script setup>
import { computed, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Card from "@/shared/components/Card.vue";
import SegmentedControl from "@/shared/components/SegmentedControl.vue";
import OverviewCards from "@/app/(dashboard)/dashboard/usage/components/OverviewCards.vue";
import UsageTable, { fmt, fmtTime } from "@/app/(dashboard)/dashboard/usage/components/UsageTable.vue";
import ProviderTopology from "@/app/(dashboard)/dashboard/usage/components/ProviderTopology.vue";
import UsageChart from "@/app/(dashboard)/dashboard/usage/components/UsageChart.vue";
import ProviderBarChart from "@/app/(dashboard)/dashboard/usage/components/ProviderBarChart.vue";
import TopModelsChart from "@/app/(dashboard)/dashboard/usage/components/TopModelsChart.vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  period: { type: String, default: undefined },
  setPeriod: { type: Function, default: undefined },
  hidePeriodSelector: { type: Boolean, default: false },
  stats: { type: Object, default: undefined },
  providers: { type: Array, default: undefined },
  sortBy: { type: String, default: undefined },
  sortOrder: { type: String, default: undefined },
});

const emit = defineEmits(["update:period", "period-change", "toggle-sort"]);

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewStats = {
  totalRequests: 12480,
  totalPromptTokens: 8432000,
  totalCachedTokens: 2104900,
  totalCompletionTokens: 1987600,
  totalCost: 42.18,
  byProvider: {
    claude: { promptTokens: 3210000, completionTokens: 842000, requests: 1642, cost: 21.4 },
    codex: { promptTokens: 2140000, completionTokens: 618000, requests: 1187, cost: 11.9 },
    gemini: { promptTokens: 1210000, completionTokens: 402000, requests: 764, cost: 4.6 },
    kiro: { promptTokens: 680000, completionTokens: 211000, requests: 402, cost: 2.8 },
    qwen: { promptTokens: 390000, completionTokens: 126000, requests: 238, cost: 1.48 },
  },
  byModel: {
    a: { rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: "2026-12-14T10:12:00.000Z" },
    b: { rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: "2026-12-14T09:24:00.000Z" },
    c: { rawModel: "gemini-2.5-pro", provider: "gemini", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: "2026-12-14T07:24:00.000Z" },
    d: { rawModel: "deepseek-v4-flash", provider: "qwen", requests: 274, promptTokens: 612000, completionTokens: 173000, cachedTokens: 96000, cost: 1.1, lastUsed: "2026-12-14T04:24:00.000Z" },
    e: { rawModel: "claude-haiku-4-5", provider: "claude", requests: 198, promptTokens: 388000, completionTokens: 118000, cachedTokens: 142000, cost: 0.9, lastUsed: "2026-12-14T01:24:00.000Z" },
  },
  byAccount: {
    acc1: { rawModel: "claude-sonnet-4-5", provider: "claude", accountName: "claude-preview@example.com", connectionId: "preview-claude-1", requests: 420, promptTokens: 1240000, completionTokens: 301000, cachedTokens: 440000, cost: 8.4, lastUsed: "2026-12-14T10:12:00.000Z" },
    acc2: { rawModel: "claude-sonnet-4-5", provider: "claude", accountName: "claude-work@example.com", connectionId: "preview-claude-2", requests: 192, promptTokens: 580000, completionTokens: 140000, cachedTokens: 200000, cost: 3.9, lastUsed: "2026-12-14T08:24:00.000Z" },
    acc3: { rawModel: "gpt-5-codex", provider: "codex", accountName: "Codex Preview", connectionId: "preview-codex-1", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: "2026-12-14T09:24:00.000Z" },
    acc4: { rawModel: "gemini-2.5-pro", provider: "gemini", accountName: "Gemini Preview", connectionId: "preview-gemini-1", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: "2026-12-14T07:24:00.000Z" },
  },
  byApiKey: {
    key1: { keyName: "Default Key", apiKeyMasked: "sk-9ro••0001", rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: "2026-12-14T10:12:00.000Z" },
    key2: { keyName: "Production Key", apiKeyMasked: "sk-9ro••0002", rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: "2026-12-14T09:24:00.000Z" },
  },
  byEndpoint: {
    ep1: { endpoint: "/v1/chat/completions", rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: "2026-12-14T10:12:00.000Z" },
    ep2: { endpoint: "/v1/responses", rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: "2026-12-14T09:24:00.000Z" },
    ep3: { endpoint: "/v1/messages", rawModel: "gemini-2.5-pro", provider: "gemini", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: "2026-12-14T07:24:00.000Z" },
  },
  activeRequests: [{ provider: "claude" }, { provider: "codex" }],
  recentRequests: [
    { model: "claude-sonnet-4-5", provider: "claude", promptTokens: 18432, completionTokens: 2048, status: "success", timestamp: "2026-12-14T10:18:00.000Z" },
    { model: "gpt-5-codex", provider: "codex", promptTokens: 9120, completionTokens: 1344, status: "success", timestamp: "2026-12-14T10:06:00.000Z" },
    { model: "gemini-2.5-pro", provider: "gemini", promptTokens: 5120, completionTokens: 0, status: "error", timestamp: "2026-12-14T09:24:00.000Z" },
    { model: "deepseek-v4-flash", provider: "qwen", promptTokens: 6340, completionTokens: 812, status: "success", timestamp: "2026-12-14T08:24:00.000Z" },
  ],
  errorProvider: "",
  pending: { byModel: {}, byAccount: {} },
};

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "claude", name: "Claude" },
  { provider: "codex", name: "Codex" },
  { provider: "gemini", name: "Gemini" },
  { provider: "kiro", name: "Kiro" },
  { provider: "opencode", name: "OpenCode" },
];

const stats = computed(() => props.stats ?? previewStats);
const providers = computed(() => props.providers ?? previewProviders);

const periodLocal = ref("today");
const period = computed(() => props.period ?? periodLocal.value);
const tableView = ref("model");
const viewMode = ref("costs");
const sortByLocal = ref("rawModel");
const sortOrderLocal = ref("asc");
const sortBy = computed(() => props.sortBy ?? sortByLocal.value);
const sortOrder = computed(() => props.sortOrder ?? sortOrderLocal.value);

function setPeriod(value) {
  if (typeof props.setPeriod === "function") props.setPeriod(value);
  if (props.period === undefined) periodLocal.value = value;
  emit("update:period", value);
  emit("period-change", value);
}

function toggleSort(tableType, field) {
  if (props.sortBy === undefined || props.sortOrder === undefined) {
    if (sortByLocal.value === field) {
      sortOrderLocal.value = sortOrderLocal.value === "asc" ? "desc" : "asc";
    } else {
      sortByLocal.value = field;
      sortOrderLocal.value = "asc";
    }
  }
  emit("toggle-sort", tableType, field);
}

function timeAgo(timestamp) {
  const diff = Math.floor((Date.now() - new Date(timestamp)) / 1000);
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}

// ponytail: TimeAgo asal me-refresh tiap 1 detik via interval — di slice statis teks dihitung sekali saat render (tanpa interval/polling), tidak seolah live.
function TimeAgoText(timestamp) {
  return timeAgo(timestamp);
}

function sortData(dataMap, pendingMap = {}, by, order) {
  return Object.entries(dataMap || {})
    .map(([key, data]) => {
      const totalTokens = (data.promptTokens || 0) + (data.completionTokens || 0);
      const totalCost = data.cost || 0;
      // ponytail: cost split is a token-share allocation of the (rate-accurate)
      // server total, not a per-rate recompute. cached is a subset of prompt, so
      // peel it out of the input share. Upgrade to a stored per-component cost
      // breakdown if exact cached-rate cost display is needed.
      const cachedTokens = data.cachedTokens || 0;
      const nonCachedInput = Math.max(0, (data.promptTokens || 0) - cachedTokens);
      const inputCost = totalTokens > 0 ? nonCachedInput * (totalCost / totalTokens) : 0;
      const cachedCost = totalTokens > 0 ? cachedTokens * (totalCost / totalTokens) : 0;
      const outputCost = totalTokens > 0 ? (data.completionTokens || 0) * (totalCost / totalTokens) : 0;
      return { ...data, key, totalTokens, totalCost, inputCost, cachedCost, outputCost, pending: pendingMap[key] || 0 };
    })
    .sort((a, b) => {
      let valA = a[by];
      let valB = b[by];
      if (typeof valA === "string") valA = valA.toLowerCase();
      if (typeof valB === "string") valB = valB.toLowerCase();
      if (valA < valB) return order === "asc" ? -1 : 1;
      if (valA > valB) return order === "asc" ? 1 : -1;
      return 0;
    });
}

function getGroupKey(item, keyField) {
  switch (keyField) {
    case "rawModel": return item.rawModel || "Unknown Model";
    case "accountName": return item.accountName || `Account ${item.connectionId?.slice(0, 8)}...` || "Unknown Account";
    case "keyName": return item.apiKeyMasked ? `${item.keyName} (${item.apiKeyMasked})` : item.keyName || "Unknown Key";
    case "endpoint": return item.endpoint || "Unknown Endpoint";
    default: return item[keyField] || "Unknown";
  }
}

function groupDataByKey(data, keyField) {
  if (!Array.isArray(data)) return [];
  const groups = {};
  data.forEach((item) => {
    const gk = getGroupKey(item, keyField);
    if (!groups[gk]) {
      groups[gk] = {
        groupKey: gk,
        summary: { requests: 0, promptTokens: 0, completionTokens: 0, cachedTokens: 0, totalTokens: 0, cost: 0, inputCost: 0, cachedCost: 0, outputCost: 0, lastUsed: null, pending: 0 },
        items: [],
      };
    }
    const s = groups[gk].summary;
    s.requests += item.requests || 0;
    s.promptTokens += item.promptTokens || 0;
    s.completionTokens += item.completionTokens || 0;
    s.cachedTokens += item.cachedTokens || 0;
    s.totalTokens += item.totalTokens || 0;
    s.cost += item.cost || 0;
    s.inputCost += item.inputCost || 0;
    s.cachedCost += item.cachedCost || 0;
    s.outputCost += item.outputCost || 0;
    s.pending += item.pending || 0;
    if (item.lastUsed && (!s.lastUsed || new Date(item.lastUsed) > new Date(s.lastUsed))) {
      s.lastUsed = item.lastUsed;
    }
    groups[gk].items.push(item);
  });
  return Object.values(groups);
}

const MODEL_COLUMNS = [
  { field: "rawModel", label: "Model" },
  { field: "provider", label: "Provider" },
  { field: "requests", label: "Requests", align: "right" },
  { field: "lastUsed", label: "Last", align: "right" },
];

const ACCOUNT_COLUMNS = [
  { field: "rawModel", label: "Model" },
  { field: "provider", label: "Provider" },
  { field: "accountName", label: "Account" },
  { field: "requests", label: "Requests", align: "right" },
  { field: "lastUsed", label: "Last", align: "right" },
];

const API_KEY_COLUMNS = [
  { field: "keyName", label: "API Key Name" },
  { field: "rawModel", label: "Model" },
  { field: "provider", label: "Provider" },
  { field: "requests", label: "Requests", align: "right" },
  { field: "lastUsed", label: "Last", align: "right" },
];

const ENDPOINT_COLUMNS = [
  { field: "endpoint", label: "Endpoint" },
  { field: "rawModel", label: "Model" },
  { field: "provider", label: "Provider" },
  { field: "requests", label: "Requests", align: "right" },
  { field: "lastUsed", label: "Last", align: "right" },
];

const TABLE_OPTIONS = [
  { value: "model", label: "Usage by Model" },
  { value: "account", label: "Usage by Account" },
  { value: "apiKey", label: "Usage by API Key" },
  { value: "endpoint", label: "Usage by Endpoint" },
];

const PERIODS = [
  { value: "today", label: "Today" },
  { value: "24h", label: "24h" },
  { value: "7d", label: "7D" },
  { value: "30d", label: "30D" },
  { value: "60d", label: "60D" },
  { value: "all", label: "All" },
];

const activeTableConfig = computed(() => {
  const s = stats.value;
  if (!s) return null;
  switch (tableView.value) {
    case "model": {
      const pendingMap = s.pending?.byModel || {};
      return {
        columns: MODEL_COLUMNS,
        groupedData: groupDataByKey(sortData(s.byModel, pendingMap, sortBy.value, sortOrder.value), "rawModel"),
        storageKey: "usage-stats:expanded-models",
        emptyMessage: "No usage recorded yet.",
      };
    }
    case "account": {
      const pendingMap = {};
      if (s?.pending?.byAccount) {
        Object.entries(s.byAccount || {}).forEach(([accountKey, data]) => {
          const connPending = s.pending.byAccount[data.connectionId];
          if (connPending) {
            const modelKey = data.provider ? `${data.rawModel} (${data.provider})` : data.rawModel;
            pendingMap[accountKey] = connPending[modelKey] || 0;
          }
        });
      }
      return {
        columns: ACCOUNT_COLUMNS,
        groupedData: groupDataByKey(sortData(s.byAccount, pendingMap, sortBy.value, sortOrder.value), "accountName"),
        storageKey: "usage-stats:expanded-accounts",
        emptyMessage: "No account-specific usage recorded yet.",
      };
    }
    case "apiKey": {
      return {
        columns: API_KEY_COLUMNS,
        groupedData: groupDataByKey(sortData(s.byApiKey, {}, sortBy.value, sortOrder.value), "keyName"),
        storageKey: "usage-stats:expanded-apikeys",
        emptyMessage: "No API key usage recorded yet.",
      };
    }
    case "endpoint":
    default: {
      return {
        columns: ENDPOINT_COLUMNS,
        groupedData: groupDataByKey(sortData(s.byEndpoint, {}, sortBy.value, sortOrder.value), "endpoint"),
        storageKey: "usage-stats:expanded-endpoints",
        emptyMessage: "No endpoint usage recorded yet.",
      };
    }
  }
});
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6">
    <div v-if="!hidePeriodSelector" class="flex w-full items-center gap-2 sm:w-auto sm:self-end">
      <SegmentedControl
        :model-value="period"
        :options="PERIODS"
        aria-label="Period"
        class="grid flex-1 grid-cols-6 items-center gap-1 p-1 sm:flex sm:flex-none"
        @update:model-value="setPeriod"
      />
    </div>

    <OverviewCards :stats="stats" />

    <div class="grid min-w-0 grid-cols-1 items-stretch gap-2 lg:grid-cols-[minmax(0,2fr)_minmax(280px,1fr)]">
      <ProviderTopology
        :providers="providers"
        :active-requests="stats.activeRequests || []"
        :last-provider="stats.recentRequests?.[0]?.provider || ''"
        :error-provider="stats.errorProvider || ''"
      />
      <Card class-name="flex min-w-0 flex-col overflow-hidden" padding="sm" style="height: 480px">
        <div class="border-b border-border px-1 py-2 shrink-0">
          <span class="text-xs font-semibold uppercase tracking-wide text-text-muted">Recent Requests</span>
        </div>
        <div v-if="!stats.recentRequests?.length" class="flex flex-1 items-center justify-center text-sm text-text-muted">No requests yet.</div>
        <div v-else class="flex-1 overflow-y-auto">
          <table class="w-full min-w-[300px] border-collapse text-xs">
            <thead class="sticky top-0 z-10 bg-bg">
              <tr class="border-b border-border">
                <th class="w-2 py-1.5 text-left font-semibold text-text-muted" />
                <th class="py-1.5 text-left font-semibold text-text-muted">Model</th>
                <th class="whitespace-nowrap py-1.5 text-right font-semibold text-text-muted">In / Out</th>
                <th class="py-1.5 text-right font-semibold text-text-muted">When</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border/50">
              <tr v-for="(r, i) in stats.recentRequests" :key="i" class="transition-colors hover:bg-surface-2">
                <td class="py-1.5">
                  <span :class="cn('block h-1.5 w-1.5 rounded-full', !r.status || r.status === 'ok' || r.status === 'success' ? 'bg-success' : 'bg-error')" />
                </td>
                <td class="max-w-[120px] truncate py-1.5 font-mono" :title="r.model">{{ r.model }}</td>
                <td class="whitespace-nowrap py-1.5 text-right">
                  <span class="text-primary">{{ fmt(r.promptTokens) }}↑</span>{{ " " }}
                  <span class="text-success">{{ fmt(r.completionTokens) }}↓</span>
                </td>
                <td class="whitespace-nowrap py-1.5 text-right text-text-muted">{{ TimeAgoText(r.timestamp) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </Card>
    </div>

    <UsageChart :period="period" />

    <div v-if="stats.byProvider || stats.byModel" class="grid min-w-0 grid-cols-1 gap-2 lg:grid-cols-2">
      <ProviderBarChart :by-provider="stats.byProvider" />
      <TopModelsChart :by-model="stats.byModel" />
    </div>

    <div class="flex flex-col gap-3">
      <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <select
          v-model="tableView"
          class="h-9 w-full cursor-pointer rounded-full px-3 text-sm font-medium text-text-main lg-inset outline-none transition-colors hover:bg-black/5 focus:ring-2 focus:ring-primary/30 dark:hover:bg-white/10 sm:w-auto"
        >
          <option v-for="opt in TABLE_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
        </select>
        <div class="grid grid-cols-2 items-center gap-1 rounded-full lg-inset p-1 sm:flex">
          <button
            type="button"
            :aria-pressed="viewMode === 'costs'"
            class="px-3 py-1 rounded-full text-sm font-medium transition-colors"
            :class="viewMode === 'costs' ? 'bg-primary text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2'"
            @click="viewMode = 'costs'"
          >
            Costs
          </button>
          <button
            type="button"
            :aria-pressed="viewMode === 'tokens'"
            class="px-3 py-1 rounded-full text-sm font-medium transition-colors"
            :class="viewMode === 'tokens' ? 'bg-primary text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2'"
            @click="viewMode = 'tokens'"
          >
            Tokens
          </button>
        </div>
      </div>
      <UsageTable
        v-if="activeTableConfig"
        title=""
        :columns="activeTableConfig.columns"
        :grouped-data="activeTableConfig.groupedData"
        :table-type="tableView"
        :sort-by="sortBy"
        :sort-order="sortOrder"
        :view-mode="viewMode"
        :storage-key="activeTableConfig.storageKey"
        :empty-message="activeTableConfig.emptyMessage"
        @toggle-sort="toggleSort"
      >
        <template #summary-cells="{ group }">
          <template v-if="tableView === 'model'">
            <td class="px-3 py-2.5 text-text-muted">—</td>
            <td class="px-3 py-2.5 text-right">{{ fmt(group.summary.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(group.summary.lastUsed) }}</td>
          </template>
          <template v-else>
            <td class="px-3 py-2.5 text-text-muted">—</td>
            <td class="px-3 py-2.5 text-text-muted">—</td>
            <td class="px-3 py-2.5 text-right">{{ fmt(group.summary.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(group.summary.lastUsed) }}</td>
          </template>
        </template>
        <template #detail-cells="{ item }">
          <template v-if="tableView === 'model'">
            <td :title="item.rawModel" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 && 'text-primary')">{{ item.rawModel }}</td>
            <td class="px-3 py-2.5"><Badge :variant="item.pending > 0 ? 'primary' : 'neutral'" size="sm">{{ item.provider }}</Badge></td>
            <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(item.lastUsed) }}</td>
          </template>
          <template v-else-if="tableView === 'account'">
            <td :title="item.accountName || `Account ${item.connectionId?.slice(0, 8)}...`" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 ? 'text-primary' : '')">{{ item.accountName || `Account ${item.connectionId?.slice(0, 8)}...` }}</td>
            <td :title="item.rawModel" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 ? 'text-primary' : '')">{{ item.rawModel }}</td>
            <td class="px-3 py-2.5"><Badge :variant="item.pending > 0 ? 'primary' : 'neutral'" size="sm">{{ item.provider }}</Badge></td>
            <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(item.lastUsed) }}</td>
          </template>
          <template v-else-if="tableView === 'apiKey'">
            <td :title="item.apiKeyMasked || item.keyName" class="px-3 py-2.5 font-mono text-xs">{{ item.apiKeyMasked || item.keyName }}</td>
            <td :title="item.rawModel" class="px-3 py-2.5">{{ item.rawModel }}</td>
            <td class="px-3 py-2.5"><Badge variant="neutral" size="sm">{{ item.provider }}</Badge></td>
            <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(item.lastUsed) }}</td>
          </template>
          <template v-else>
            <td :title="item.endpoint" class="px-3 py-2.5 font-mono text-sm">{{ item.endpoint }}</td>
            <td :title="item.rawModel" class="px-3 py-2.5">{{ item.rawModel }}</td>
            <td class="px-3 py-2.5"><Badge variant="neutral" size="sm">{{ item.provider }}</Badge></td>
            <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
            <td class="px-3 py-2.5 text-right text-text-muted whitespace-nowrap">{{ fmtTime(item.lastUsed) }}</td>
          </template>
        </template>
      </UsageTable>
    </div>
  </div>
</template>
