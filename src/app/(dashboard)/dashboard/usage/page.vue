<!-- ponytail: port visual 1:1 dari 9router usage/page.js + orchestrator shared UsageStats dipakai langsung (props period/stats/providers/sortBy/sortOrder). Stats kini dari GET /api/usage/stats nyata (pola usage.rs Leptos, sequential per periode, gagal pertahankan data lama); tab logs dari GET /api/usage/request-details nyata via baris string RequestLogger (gagal -> preview lokal). Sort lokal tanpa URL router; tanpa polling/SSE palsu. SegmentedControl shared dipakai untuk tabs+period. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Loading from "@/shared/components/Loading.vue";
import RequestDetailsTab from "./components/RequestDetailsTab.vue";
import UsageStats from "@/shared/components/UsageStats.vue";
import SegmentedControl from "@/shared/components/SegmentedControl.vue";
import RequestLogger from "@/shared/components/RequestLogger.vue";

const PERIODS = [
  { value: "today", label: "Today" },
  { value: "24h", label: "24h" },
  { value: "7d", label: "7D" },
  { value: "30d", label: "30D" },
  { value: "60d", label: "60D" },
  { value: "all", label: "All" },
];

// asal: tab dari URL ?tab= (overview|logs|details) — dipertahankan sebagai state lokal (tanpa router.push).
const activeTab = ref("overview");
const period = ref("today");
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

const stats = ref(structuredClone(previewStats));
const providers = ref([...previewProviders]);
const logs = ref([...previewLogs()]);

function numVal(v) {
  const n = typeof v === "number" ? v : Number(v);
  return Number.isFinite(n) ? n : 0;
}
function txtVal(v) {
  return typeof v === "string" ? v : "";
}
function isPlainObj(v) {
  return !!v && typeof v === "object" && !Array.isArray(v);
}
function groupRows(v, group) {
  const g = isPlainObj(v) ? v[group] : null;
  return isPlainObj(g) ? Object.entries(g) : null;
}
function applyStats(v) {
  if (!isPlainObj(v)) return;
  const next = { ...stats.value };
  if (groupRows(v, "byProvider")) next.byProvider = Object.fromEntries(groupRows(v, "byProvider").map(([k, r]) => [k, { promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), requests: numVal(r.requests), cost: numVal(r.cost) }]));
  if (groupRows(v, "byModel")) next.byModel = Object.fromEntries(groupRows(v, "byModel").map(([k, r]) => [k, { rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byAccount")) next.byAccount = Object.fromEntries(groupRows(v, "byAccount").map(([k, r]) => [k, { rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), accountName: txtVal(r.accountName), connectionId: txtVal(r.connectionId), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byApiKey")) next.byApiKey = Object.fromEntries(groupRows(v, "byApiKey").map(([k, r]) => [k, { keyName: txtVal(r.keyName), apiKeyMasked: txtVal(r.apiKeyMasked), rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byEndpoint")) next.byEndpoint = Object.fromEntries(groupRows(v, "byEndpoint").map(([k, r]) => [k, { endpoint: txtVal(r.endpoint), rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (Array.isArray(v.recentRequests)) next.recentRequests = v.recentRequests.map((r) => ({ model: txtVal(r.model), provider: txtVal(r.provider), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), status: txtVal(r.status), timestamp: txtVal(r.timestamp) }));
  next.totalRequests = numVal(v.totalRequests);
  next.totalPromptTokens = numVal(v.totalPromptTokens);
  next.totalCachedTokens = numVal(v.totalCachedTokens);
  next.totalCompletionTokens = numVal(v.totalCompletionTokens);
  next.totalCost = numVal(v.totalCost);
  stats.value = next;
}
async function loadUsageStats() {
  const p = period.value;
  try {
    const res = await fetch(`/api/usage/stats?period=${encodeURIComponent(p)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (p === period.value) applyStats(v);
  } catch {
    // ponytail: gagal fetch pertahankan data lama (pola Leptos).
  }
}
function detailPrompt(d) {
  const t = isPlainObj(d.tokens) ? d.tokens : {};
  const first = (...fields) => {
    for (const f of fields) {
      const n = numVal(t[f]);
      if (n !== 0) return n;
    }
    return 0;
  };
  const cached = first("cached_tokens", "cache_read_input_tokens");
  return Math.max(first("prompt_tokens", "input_tokens"), cached);
}
function detailCompletion(d) {
  const t = isPlainObj(d.tokens) ? d.tokens : {};
  const first = (...fields) => {
    for (const f of fields) {
      const n = numVal(t[f]);
      if (n !== 0) return n;
    }
    return 0;
  };
  return first("completion_tokens", "output_tokens");
}
function logsFromDetails(list) {
  return list.map((d) => {
    const ts = txtVal(d.timestamp).replace("T", " ");
    const dt = ts.length >= 19 ? ts.slice(0, 19) : ts;
    const status = d.status === "success" ? "OK" : d.status === "error" ? "FAILED" : txtVal(d.status);
    return [dt, txtVal(d.model), txtVal(d.provider), txtVal(d.connectionId), String(detailPrompt(d)), String(detailCompletion(d)), status].join(" | ");
  });
}
async function loadLogs() {
  try {
    const res = await fetch("/api/usage/request-details?page=1&pageSize=50", { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (v && Array.isArray(v.details)) logs.value = logsFromDetails(v.details);
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal.
  }
}
onMounted(() => {
  loadUsageStats();
  loadLogs();
});
watch(period, () => {
  loadUsageStats();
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

const TAB_OPTIONS = [
  { value: "overview", label: "Overview" },
  { value: "details", label: "Details" },
];

function handleTabChange(value) {
  if (value === activeTab.value) return;
  activeTab.value = value;
}

// RequestLogger shared (tab logs asal, hanya tercapai via ?tab=logs) — logs dari preview lokal, diganti GET request-details bila sukses.
function previewLogs() {
  return [
    "2026-12-14 10:24:31 | claude-sonnet-4-5 | claude | claude-preview@example.com | 18432 | 2048 | OK",
    "2026-12-14 10:21:07 | gpt-5-codex | codex | Codex Preview | 9120 | 1344 | OK",
    "2026-12-14 10:18:44 | gemini-2.5-pro | gemini | Gemini Preview | 5120 | 0 | FAILED",
    "2026-12-14 10:15:02 | claude-sonnet-4-5 | claude | claude-preview@example.com | 24576 | 3102 | OK",
  ];
}
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
    <!-- Tabs + period selector on same row -->
    <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
      <SegmentedControl aria-label="View" :options="TAB_OPTIONS" :value="activeTab" class-name="w-full sm:w-auto" @change="handleTabChange" />
      <SegmentedControl v-if="activeTab === 'overview'" size="sm" aria-label="Period" :options="PERIODS" :value="period" class-name="w-full sm:w-auto" @change="(v) => (period = v)" @update:model-value="(v) => (period = v)" />
    </div>

    <UsageStats v-if="activeTab === 'overview'" hide-period-selector :period="period" :set-period="(v) => (period = v)" :stats="stats" :providers="providers" :sort-by="sortBy" :sort-order="sortOrder" @toggle-sort="toggleSort" @update:period="(v) => (period = v)" />

    <RequestLogger v-else-if="activeTab === 'logs'" :logs="logs" />

    <RequestDetailsTab v-else-if="activeTab === 'details'" />

    <Loading v-if="false" type="card" />
  </div>
</template>
