<!-- ponytail: port visual 1:1 dari 9router usage/page.js + orchestrator shared UsageStats (shared/components/UsageStats.js adalah stub .rs di repo ini -> dirender setara lokal di file ini). Asal memanggil endpoint usage/providers + streaming SSE — di slice statis diganti data preview lokal, sort lokal tanpa URL router; logs tab asal RequestLogger shared dirender setara lokal (tanpa polling). SegmentedControl shared belum terport Vue -> grup tombol lokal setara. -->
<script setup>
import { computed, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Badge from "@/shared/components/Badge.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Loading from "@/shared/components/Loading.vue";
import OverviewCards from "./components/OverviewCards.vue";
import UsageChart from "./components/UsageChart.vue";
import ProviderBarChart from "./components/ProviderBarChart.vue";
import TopModelsChart from "./components/TopModelsChart.vue";
import ProviderTopology from "./components/ProviderTopology.vue";
import UsageTable, { fmt, fmtTime } from "./components/UsageTable.vue";
import RequestDetailsTab from "./components/RequestDetailsTab.vue";
import { cn } from "@/shared/utils/cn.js";

const PERIODS = [
  { value: "today", label: "Today" },
  { value: "24h", label: "24h" },
  { value: "7d", label: "7D" },
  { value: "30d", label: "30D" },
  { value: "60d", label: "60D" },
  { value: "all", label: "All" },
];

const TABLE_OPTIONS = [
  { value: "model", label: "Usage by Model" },
  { value: "account", label: "Usage by Account" },
  { value: "apiKey", label: "Usage by API Key" },
  { value: "endpoint", label: "Usage by Endpoint" },
];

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

// asal: tab dari URL ?tab= (overview|logs|details) — dipertahankan sebagai state lokal (tanpa router.push).
const activeTab = ref("overview");
const period = ref("today");
const tableView = ref("model");
const viewMode = ref("costs");
const sortBy = ref("rawModel");
const sortOrder = ref("asc");

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "claude", name: "Claude" },
  { provider: "codex", name: "Codex" },
  { provider: "gemini", name: "Gemini" },
  { provider: "kiro", name: "Kiro" },
  { provider: "opencode", name: "OpenCode" },
];

function hoursAgo(h) {
  return new Date(Date.now() - h * 3600 * 1000).toISOString();
}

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
    a: { rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: hoursAgo(0.2) },
    b: { rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: hoursAgo(1) },
    c: { rawModel: "gemini-2.5-pro", provider: "gemini", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: hoursAgo(3) },
    d: { rawModel: "deepseek-v4-flash", provider: "qwen", requests: 274, promptTokens: 612000, completionTokens: 173000, cachedTokens: 96000, cost: 1.1, lastUsed: hoursAgo(6) },
    e: { rawModel: "claude-haiku-4-5", provider: "claude", requests: 198, promptTokens: 388000, completionTokens: 118000, cachedTokens: 142000, cost: 0.9, lastUsed: hoursAgo(9) },
  },
  byAccount: {
    acc1: { rawModel: "claude-sonnet-4-5", provider: "claude", accountName: "claude-preview@example.com", connectionId: "preview-claude-1", requests: 420, promptTokens: 1240000, completionTokens: 301000, cachedTokens: 440000, cost: 8.4, lastUsed: hoursAgo(0.2) },
    acc2: { rawModel: "claude-sonnet-4-5", provider: "claude", accountName: "claude-work@example.com", connectionId: "preview-claude-2", requests: 192, promptTokens: 580000, completionTokens: 140000, cachedTokens: 200000, cost: 3.9, lastUsed: hoursAgo(2) },
    acc3: { rawModel: "gpt-5-codex", provider: "codex", accountName: "Codex Preview", connectionId: "preview-codex-1", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: hoursAgo(1) },
    acc4: { rawModel: "gemini-2.5-pro", provider: "gemini", accountName: "Gemini Preview", connectionId: "preview-gemini-1", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: hoursAgo(3) },
  },
  byApiKey: {
    key1: { keyName: "Default Key", apiKeyMasked: "sk-9ro••0001", rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: hoursAgo(0.2) },
    key2: { keyName: "Production Key", apiKeyMasked: "sk-9ro••0002", rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: hoursAgo(1) },
  },
  byEndpoint: {
    ep1: { endpoint: "/v1/chat/completions", rawModel: "claude-sonnet-4-5", provider: "claude", requests: 612, promptTokens: 1820000, completionTokens: 441000, cachedTokens: 640000, cost: 12.3, lastUsed: hoursAgo(0.2) },
    ep2: { endpoint: "/v1/responses", rawModel: "gpt-5-codex", provider: "codex", requests: 489, promptTokens: 1260000, completionTokens: 358000, cachedTokens: 420000, cost: 9.1, lastUsed: hoursAgo(1) },
    ep3: { endpoint: "/v1/messages", rawModel: "gemini-2.5-pro", provider: "gemini", requests: 356, promptTokens: 940000, completionTokens: 287000, cachedTokens: 180000, cost: 4.2, lastUsed: hoursAgo(3) },
  },
  activeRequests: [{ provider: "claude" }, { provider: "codex" }],
  recentRequests: [
    { model: "claude-sonnet-4-5", provider: "claude", promptTokens: 18432, completionTokens: 2048, status: "success", timestamp: hoursAgo(0.1) },
    { model: "gpt-5-codex", provider: "codex", promptTokens: 9120, completionTokens: 1344, status: "success", timestamp: hoursAgo(0.4) },
    { model: "gemini-2.5-pro", provider: "gemini", promptTokens: 5120, completionTokens: 0, status: "error", timestamp: hoursAgo(1.2) },
    { model: "deepseek-v4-flash", provider: "qwen", promptTokens: 6340, completionTokens: 812, status: "success", timestamp: hoursAgo(2) },
  ],
  errorProvider: "",
  pending: { byModel: {}, byAccount: {} },
};

const stats = previewStats;
const providers = previewProviders;

// RecentRequests (komponen lokal asal di UsageStats.js) — TimeAgo statis tanpa interval.
function timeAgo(timestamp) {
  const diff = Math.floor((Date.now() - new Date(timestamp)) / 1000);
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}

function sortData(dataMap, pendingMap = {}, by, order) {
  return Object.entries(dataMap || {})
    .map(([key, data]) => {
      const totalTokens = (data.promptTokens || 0) + (data.completionTokens || 0);
      const totalCost = data.cost || 0;
      // ponytail: cost split is a token-share allocation of the (rate-accurate)
      // server total, not a per-rate recompute (asal).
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

const activeTableConfig = computed(() => {
  switch (tableView.value) {
    case "model": {
      const pendingMap = stats.pending?.byModel || {};
      return {
        columns: MODEL_COLUMNS,
        groupedData: groupDataByKey(sortData(stats.byModel, pendingMap, sortBy.value, sortOrder.value), "rawModel"),
        storageKey: "usage-stats:expanded-models",
        emptyMessage: "No usage recorded yet.",
      };
    }
    case "account": {
      const pendingMap = {};
      if (stats?.pending?.byAccount) {
        Object.entries(stats.byAccount || {}).forEach(([accountKey, data]) => {
          const connPending = stats.pending.byAccount[data.connectionId];
          if (connPending) {
            const modelKey = data.provider ? `${data.rawModel} (${data.provider})` : data.rawModel;
            pendingMap[accountKey] = connPending[modelKey] || 0;
          }
        });
      }
      return {
        columns: ACCOUNT_COLUMNS,
        groupedData: groupDataByKey(sortData(stats.byAccount, pendingMap, sortBy.value, sortOrder.value), "accountName"),
        storageKey: "usage-stats:expanded-accounts",
        emptyMessage: "No account-specific usage recorded yet.",
      };
    }
    case "apiKey": {
      return {
        columns: API_KEY_COLUMNS,
        groupedData: groupDataByKey(sortData(stats.byApiKey, {}, sortBy.value, sortOrder.value), "keyName"),
        storageKey: "usage-stats:expanded-apikeys",
        emptyMessage: "No API key usage recorded yet.",
      };
    }
    case "endpoint":
    default: {
      return {
        columns: ENDPOINT_COLUMNS,
        groupedData: groupDataByKey(sortData(stats.byEndpoint, {}, sortBy.value, sortOrder.value), "endpoint"),
        storageKey: "usage-stats:expanded-endpoints",
        emptyMessage: "No endpoint usage recorded yet.",
      };
    }
  }
});

// asal: toggleSort menulis ke URL searchParams — di slice statis hanya state lokal.
function toggleSort(tableType, field) {
  void tableType;
  if (sortBy.value === field) {
    sortOrder.value = sortOrder.value === "asc" ? "desc" : "asc";
  } else {
    sortBy.value = field;
    sortOrder.value = "asc";
  }
}

// ponytail: SegmentedControl shared belum terport — grup tombol lokal setara asal.
const TAB_OPTIONS = [
  { value: "overview", label: "Overview" },
  { value: "details", label: "Details" },
];

function handleTabChange(value) {
  if (value === activeTab.value) return;
  activeTab.value = value;
}

// RecentRequests lokal asal — tanpa tick interval (TimeAgo statis).
const recentTick = ref(0);
watch(recentTick, () => {});

// RequestLogger setara lokal (tab logs asal, hanya tercapai via ?tab=logs).
const logsAutoRefresh = ref(true);
const previewLogs = [
  "2026-12-14 10:24:31 | claude-sonnet-4-5 | claude | claude-preview@example.com | 18432 | 2048 | OK",
  "2026-12-14 10:21:07 | gpt-5-codex | codex | Codex Preview | 9120 | 1344 | OK",
  "2026-12-14 10:18:44 | gemini-2.5-pro | gemini | Gemini Preview | 5120 | 0 | FAILED",
  "2026-12-14 10:15:02 | claude-sonnet-4-5 | claude | claude-preview@example.com | 24576 | 3102 | OK",
];
const parsedLogs = computed(() =>
  previewLogs
    .map((log) => log.split(" | "))
    .filter((parts) => parts.length >= 7)
    .map((parts) => ({ parts, status: parts[6] })),
);
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
    <!-- Tabs + period selector on same row -->
    <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
      <div
        role="group"
        aria-label="View"
        class="inline-flex w-full items-center overflow-x-auto rounded-full p-1 lg-inset sm:w-auto"
      >
        <button
          v-for="option in TAB_OPTIONS"
          :key="option.value"
          type="button"
          :aria-pressed="activeTab === option.value"
          class="lg-btn shrink-0 rounded-full px-4 py-2 text-sm font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)]"
          :class="activeTab === option.value ? 'lg-segment-active bg-white/90 text-text-main dark:bg-white/12' : 'text-text-muted hover:text-text-main'"
          @click="handleTabChange(option.value)"
        >
          {{ option.label }}
        </button>
      </div>
      <div
        v-if="activeTab === 'overview'"
        role="group"
        aria-label="Period"
        class="inline-flex w-full items-center overflow-x-auto rounded-full p-1 lg-inset sm:w-auto"
      >
        <button
          v-for="option in PERIODS"
          :key="option.value"
          type="button"
          :aria-pressed="period === option.value"
          class="lg-btn shrink-0 rounded-full px-4 py-1 text-xs font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)]"
          :class="period === option.value ? 'lg-segment-active bg-white/90 text-text-main dark:bg-white/12' : 'text-text-muted hover:text-text-main'"
          @click="period = option.value"
        >
          {{ option.label }}
        </button>
      </div>
    </div>

    <div v-if="activeTab === 'overview'" class="flex min-w-0 flex-col gap-6">
      <!-- Overview cards -->
      <OverviewCards :stats="stats" />

      <!-- Provider topology + Recent Requests -->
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
                  <td class="whitespace-nowrap py-1.5 text-right text-text-muted">{{ timeAgo(r.timestamp) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </Card>
      </div>

      <!-- Token / Cost chart - sync period -->
      <UsageChart :period="period" />

      <!-- Provider and model breakdown charts -->
      <div v-if="stats.byProvider || stats.byModel" class="grid min-w-0 grid-cols-1 gap-2 lg:grid-cols-2">
        <ProviderBarChart :by-provider="stats.byProvider" />
        <TopModelsChart :by-model="stats.byModel" />
      </div>

      <!-- Table with dropdown selector -->
      <div class="flex flex-col gap-3">
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
          <select
            v-model="tableView"
            class="h-9 w-full cursor-pointer rounded-full px-3 text-sm font-medium text-text-main lg-inset outline-none transition-colors hover:bg-black/5 focus:ring-2 focus:ring-primary/30 dark:hover:bg-white/10 sm:w-auto"
          >
            <option v-for="opt in TABLE_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
          </select>
          <div class="grid grid-cols-2 items-center gap-1 rounded-full p-1 lg-inset sm:flex">
            <button
              type="button"
              class="rounded-full px-3 py-1 text-sm font-medium transition-colors"
              :class="viewMode === 'costs' ? 'bg-primary text-white shadow-sm' : 'text-text-muted hover:bg-surface-2 hover:text-text-main'"
              @click="viewMode = 'costs'"
            >
              Costs
            </button>
            <button
              type="button"
              class="rounded-full px-3 py-1 text-sm font-medium transition-colors"
              :class="viewMode === 'tokens' ? 'bg-primary text-white shadow-sm' : 'text-text-muted hover:text-text-main hover:bg-surface-2 hover:text-text-main'"
              @click="viewMode = 'tokens'"
            >
              Tokens
            </button>
          </div>
        </div>
        <UsageTable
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
          <template #detail-cells="{ item }">
            <template v-if="tableView === 'model'">
              <td :title="item.rawModel" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 && 'text-primary')">{{ item.rawModel }}</td>
              <td class="px-3 py-2.5"><Badge :variant="item.pending > 0 ? 'primary' : 'neutral'" size="sm">{{ item.provider }}</Badge></td>
              <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(item.lastUsed) }}</td>
            </template>
            <template v-else-if="tableView === 'account'">
              <td :title="item.accountName || `Account ${item.connectionId?.slice(0, 8)}...`" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 && 'text-primary')">{{ item.accountName || `Account ${item.connectionId?.slice(0, 8)}...` }}</td>
              <td :title="item.rawModel" :class="cn('px-3 py-2.5 font-medium transition-colors', item.pending > 0 && 'text-primary')">{{ item.rawModel }}</td>
              <td class="px-3 py-2.5"><Badge :variant="item.pending > 0 ? 'primary' : 'neutral'" size="sm">{{ item.provider }}</Badge></td>
              <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(item.lastUsed) }}</td>
            </template>
            <template v-else-if="tableView === 'apiKey'">
              <td :title="item.apiKeyMasked || item.keyName" class="px-3 py-2.5 font-mono text-xs font-medium">{{ item.apiKeyMasked || item.keyName }}</td>
              <td :title="item.rawModel" class="px-3 py-2.5">{{ item.rawModel }}</td>
              <td class="px-3 py-2.5"><Badge variant="neutral" size="sm">{{ item.provider }}</Badge></td>
              <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(item.lastUsed) }}</td>
            </template>
            <template v-else>
              <td :title="item.endpoint" class="px-3 py-2.5 font-mono text-sm font-medium">{{ item.endpoint }}</td>
              <td :title="item.rawModel" class="px-3 py-2.5">{{ item.rawModel }}</td>
              <td class="px-3 py-2.5"><Badge variant="neutral" size="sm">{{ item.provider }}</Badge></td>
              <td class="px-3 py-2.5 text-right">{{ fmt(item.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(item.lastUsed) }}</td>
            </template>
          </template>
          <template #summary-cells="{ group }">
            <template v-if="tableView === 'model'">
              <td class="px-3 py-2.5 text-text-muted">—</td>
              <td class="px-3 py-2.5 text-right">{{ fmt(group.summary.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(group.summary.lastUsed) }}</td>
            </template>
            <template v-else>
              <td class="px-3 py-2.5 text-text-muted">—</td>
              <td class="px-3 py-2.5 text-text-muted">—</td>
              <td class="px-3 py-2.5 text-right">{{ fmt(group.summary.requests) }}</td>
              <td class="whitespace-nowrap px-3 py-2.5 text-right text-text-muted">{{ fmtTime(group.summary.lastUsed) }}</td>
            </template>
          </template>
        </UsageTable>
      </div>
    </div>

    <!-- ponytail: tab logs asal hanya via URL ?tab=logs (RequestLogger shared) — dirender setara lokal tanpa polling. -->
    <div v-else-if="activeTab === 'logs'" class="flex flex-col gap-4">
      <div class="flex items-center justify-between">
        <h2 class="text-xl font-semibold">Request Logs</h2>
        <div class="flex items-center gap-2">
          <Toggle v-model="logsAutoRefresh" size="sm" label="Auto Refresh (3s)" />
        </div>
      </div>
      <Card class-name="overflow-hidden bg-surface-2" padding="none">
        <div class="max-h-[600px] overflow-x-auto overflow-y-auto p-0 font-mono text-xs">
          <div v-if="parsedLogs.length === 0" class="p-8 text-center text-text-muted">No logs recorded yet.</div>
          <table v-else class="w-full border-collapse whitespace-nowrap text-left">
            <thead class="sticky top-0 z-10 border-b border-border bg-surface-2">
              <tr>
                <th class="border-r border-border px-3 py-2">DateTime</th>
                <th class="border-r border-border px-3 py-2">Model</th>
                <th class="border-r border-border px-3 py-2">Provider</th>
                <th class="border-r border-border px-3 py-2">Account</th>
                <th class="border-r border-border px-3 py-2">In</th>
                <th class="border-r border-border px-3 py-2">Out</th>
                <th class="px-3 py-2">Status</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border/50">
              <tr
                v-for="(row, i) in parsedLogs"
                :key="i"
                :class="cn('transition-colors hover:bg-primary/5', row.status.includes('PENDING') && 'bg-primary/5')"
              >
                <td class="border-r border-border px-3 py-1.5 text-text-muted">{{ row.parts[0] }}</td>
                <td class="border-r border-border px-3 py-1.5 font-medium">{{ row.parts[1] }}</td>
                <td class="border-r border-border px-3 py-1.5">
                  <span class="rounded bg-surface-2 px-1.5 py-0.5 text-[10px] font-bold uppercase">{{ row.parts[2] }}</span>
                </td>
                <td class="max-w-[150px] truncate border-r border-border px-3 py-1.5" :title="row.parts[3]">{{ row.parts[3] }}</td>
                <td class="border-r border-border px-3 py-1.5 text-right text-primary">{{ row.parts[4] }}</td>
                <td class="border-r border-border px-3 py-1.5 text-right text-success">{{ row.parts[5] }}</td>
                <td
                  :class="cn('px-3 py-1.5 font-bold', row.status.includes('OK') ? 'text-success' : row.status.includes('FAILED') ? 'text-error' : 'animate-pulse text-primary')"
                >{{ row.status }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </Card>
      <div class="text-[10px] italic text-text-muted">Logs are loaded from the request history database.</div>
    </div>

    <RequestDetailsTab v-else-if="activeTab === 'details'" />

    <Loading v-if="false" type="card" />
  </div>
</template>
