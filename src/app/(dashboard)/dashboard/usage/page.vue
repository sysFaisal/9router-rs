<!-- ponytail: port visual 1:1 dari 9router usage/page.js + orchestrator shared UsageStats dipakai langsung (props period/stats/providers/sortBy/sortOrder). Stats kini dari GET /api/usage/stats nyata (pola usage.rs Leptos, sequential per periode, gagal -> error apa adanya); tab logs dari GET /api/usage/request-details nyata via baris string RequestLogger (gagal -> error apa adanya, daftar kosong). Sort lokal tanpa URL router; tanpa polling/SSE palsu. SegmentedControl shared dipakai untuk tabs+period. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Loading from "@/shared/components/Loading.vue";
import RequestDetailsTab from "./components/RequestDetailsTab.vue";
import UsageStats from "@/shared/components/UsageStats.vue";
import SegmentedControl from "@/shared/components/SegmentedControl.vue";
import RequestLogger from "@/shared/components/RequestLogger.vue";
import { cachedGet } from "@/shared/utils/api.js";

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

// ponytail: stats/providers/logs hanya dari endpoint usage nyata di bawah;
// kosong (nol) sampai fetch selesai, error ditampilkan apa adanya.
const stats = ref({
  totalRequests: 0, totalPromptTokens: 0, totalCachedTokens: 0, totalCompletionTokens: 0, totalCost: 0,
  byProvider: {}, byModel: {}, byAccount: {}, byApiKey: {}, byEndpoint: {},
  activeRequests: [], recentRequests: [], errorProvider: "", pending: { byModel: {}, byAccount: {} },
});
const providers = ref([]);
const logs = ref([]);
const logsLoading = ref(false);
const statsLoading = ref(true);
const hasLoadedStats = ref(false);
const statsError = ref("");
let statsSeq = 0;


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
function applyRealtime(v) {
  if (!isPlainObj(v)) return;
  const next = { ...stats.value };
  if (Array.isArray(v.activeRequests)) next.activeRequests = v.activeRequests.map((r) => ({ ...r }));
  if (Array.isArray(v.recentRequests)) next.recentRequests = v.recentRequests.map((r) => ({ model: txtVal(r.model), provider: txtVal(r.provider), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), status: txtVal(r.status), timestamp: txtVal(r.timestamp) }));
  if (typeof v.errorProvider === "string") next.errorProvider = v.errorProvider;
  if (isPlainObj(v.pending)) next.pending = v.pending;
  stats.value = next;
}
function applyStats(v) {
  if (!isPlainObj(v)) return;
  const next = { ...stats.value };
  if (groupRows(v, "byProvider")) next.byProvider = Object.fromEntries(groupRows(v, "byProvider").map(([k, r]) => [k, { promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), requests: numVal(r.requests), cost: numVal(r.cost) }]));
  if (groupRows(v, "byModel")) next.byModel = Object.fromEntries(groupRows(v, "byModel").map(([k, r]) => [k, { rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byAccount")) next.byAccount = Object.fromEntries(groupRows(v, "byAccount").map(([k, r]) => [k, { rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), accountName: txtVal(r.accountName), connectionId: txtVal(r.connectionId), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byApiKey")) next.byApiKey = Object.fromEntries(groupRows(v, "byApiKey").map(([k, r]) => [k, { keyName: txtVal(r.keyName), apiKeyMasked: txtVal(r.apiKeyMasked), rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (groupRows(v, "byEndpoint")) next.byEndpoint = Object.fromEntries(groupRows(v, "byEndpoint").map(([k, r]) => [k, { endpoint: txtVal(r.endpoint), rawModel: txtVal(r.rawModel), provider: txtVal(r.provider), requests: numVal(r.requests), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), cachedTokens: numVal(r.cachedTokens), cost: numVal(r.cost), lastUsed: txtVal(r.lastUsed) }]));
  if (Array.isArray(v.recentRequests)) next.recentRequests = v.recentRequests.map((r) => ({ model: txtVal(r.model), provider: txtVal(r.provider), promptTokens: numVal(r.promptTokens), completionTokens: numVal(r.completionTokens), status: txtVal(r.status), timestamp: txtVal(r.timestamp) }));
  if (Array.isArray(v.activeRequests)) next.activeRequests = v.activeRequests.map((r) => ({ ...r }));
  if (typeof v.errorProvider === "string") next.errorProvider = v.errorProvider;
  if (isPlainObj(v.pending)) next.pending = v.pending;
  next.totalRequests = numVal(v.totalRequests);
  next.totalPromptTokens = numVal(v.totalPromptTokens);
  next.totalCachedTokens = numVal(v.totalCachedTokens);
  next.totalCompletionTokens = numVal(v.totalCompletionTokens);
  next.totalCost = numVal(v.totalCost);
  stats.value = next;
}
async function loadUsageStats() {
  const p = period.value;
  const seq = ++statsSeq;
  if (!hasLoadedStats.value) {
    statsLoading.value = true;
  }
  statsError.value = "";
  try {
    const res = await fetch(`/api/usage/stats?period=${encodeURIComponent(p)}`, { credentials: "same-origin" });
    const v = await res.json().catch(() => null);
    if (!res.ok) throw new Error(v?.error ? String(v.error) : `HTTP ${res.status}`);
    if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error("Invalid usage stats response");
    if (seq === statsSeq && p === period.value) {
      hasLoadedStats.value = true;
      applyStats(v);
    }
  } catch (e) {
    if (seq === statsSeq && p === period.value) statsError.value = e?.message || "Failed to load usage stats";
  } finally {
    if (seq === statsSeq) {
      statsLoading.value = false;
    }
  }
}
// Topology asal (UsageStats.js) membangun daftaranya dari koneksi aktif
// (/api/providers — satu baris per provider) + provider noAuth dari registry,
// BUKAN dari statistik periode berjalan. Nama manusiawi node custom berasal
// dari /api/provider-nodes; config display dipakai untuk label/warna Node.
async function loadUsageProviders() {
  try {
    const [connData, nodesData, catalogData] = await Promise.all([
      cachedGet("/api/providers", 30000),
      fetch("/api/provider-nodes", { credentials: "same-origin" }).then(async (res) => {
        const v = await res.json().catch(() => null);
        if (!res.ok) throw new Error(v?.error ? String(v.error) : `HTTP ${res.status}`);
        if (!v || !Array.isArray(v.nodes)) throw new Error("Invalid provider nodes response");
        return v;
      }),
      cachedGet("/api/providers/catalog?lite=1", 30000),
    ]);
    const conns = connData && Array.isArray(connData.connections) ? connData.connections : null;
    if (!conns) throw new Error("Invalid providers response");
    const catalog = catalogData && Array.isArray(catalogData.providers)
      ? catalogData.providers.filter((p) => p && String(p.id || "").trim())
      : null;
    if (!catalog) throw new Error("Invalid provider catalog response");

    const displayById = new Map(catalog.map((p) => [String(p.id), p]));
    const nodeNames = new Map(nodesData.nodes.map((n) => [String(n.id || ""), n.name]));
    const isLlm = (pid) => {
      const kinds = displayById.get(pid)?.serviceKinds;
      return !kinds || (Array.isArray(kinds) && kinds.includes("llm"));
    };
    const seen = new Set();
    const rows = [];
    for (const c of conns) {
      if (!c || typeof c !== "object") continue;
      const pid = String(c.provider || "").trim();
      if (!pid || c.isActive === false || seen.has(pid) || !isLlm(pid)) continue;
      const disp = displayById.get(pid);
      if (disp?.hidden) continue;
      seen.add(pid);
      rows.push({
        provider: pid,
        name: String(disp?.name || c.name || pid),
        ...(nodeNames.has(pid) ? { nodeName: String(nodeNames.get(pid) || pid) } : {}),
        ...(disp?.color || disp?.display?.color ? { color: String(disp.color || disp.display.color) } : {}),
        ...(disp?.textIcon || disp?.display?.textIcon ? { textIcon: String(disp.textIcon || disp.display.textIcon) } : {}),
      });
    }
    for (const p of catalog) {
      const pid = String(p.id);
      if (!p.noAuth || p.hidden || seen.has(pid) || !isLlm(pid)) continue;
      seen.add(pid);
      rows.push({
        provider: pid,
        name: String(p.name || pid),
        ...(p.color || p.display?.color ? { color: String(p.color || p.display.color) } : {}),
        ...(p.textIcon || p.display?.textIcon ? { textIcon: String(p.textIcon || p.display.textIcon) } : {}),
      });
    }
    providers.value = rows;
  } catch (e) {
    providers.value = [];
    statsError.value = statsError.value || (e?.message || "Failed to load usage providers");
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
  logsLoading.value = true;
  try {
    const res = await fetch("/api/usage/request-details?page=1&pageSize=50", { credentials: "same-origin" });
    const v = await res.json().catch(() => null);
    if (!res.ok) throw new Error(v?.error ? String(v.error) : `HTTP ${res.status}`);
    if (!v || !Array.isArray(v.details)) throw new Error("Invalid request details response");
    logs.value = logsFromDetails(v.details);
  } catch (e) {
    logs.value = [];
    statsError.value = statsError.value || (e?.message || "Failed to load logs");
  } finally {
    logsLoading.value = false;
  }
}
// ponytail: SSE sama seperti asal UsageStats.js — hanya field real-time yang di-merge, total REST per periode tidak ditimpa. EventSource auto-reconnect bawaan browser.
let usageStream = null;
function connectUsageStream() {
  try {
    usageStream = new EventSource("/api/usage/stream");
    usageStream.onmessage = (e) => {
      try { applyRealtime(JSON.parse(e.data)); } catch {}
    };
    usageStream.onerror = () => {};
  } catch {}
}
onMounted(() => {
  loadUsageStats();
  loadUsageProviders();
  loadLogs();
  connectUsageStream();
});
onBeforeUnmount(() => {
  if (usageStream) { usageStream.close(); usageStream = null; }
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
  { value: "logs", label: "Logs" },
];

function handleTabChange(value) {
  if (value === activeTab.value) return;
  activeTab.value = value;
  // Muat ulang saat masuk tab Logs supaya request terbaru langsung tampil.
  if (value === "logs") loadLogs();
}

</script>

<template>
  <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
    <!-- Tabs + period selector on same row -->
    <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
      <SegmentedControl aria-label="View" :options="TAB_OPTIONS" :value="activeTab" class-name="w-full sm:w-auto" @change="handleTabChange" />
      <SegmentedControl v-if="activeTab === 'overview'" size="sm" aria-label="Period" :options="PERIODS" :value="period" class-name="w-full sm:w-auto" @change="(v) => (period = v)" />
    </div>

    <div v-if="statsLoading" class="flex flex-col gap-6">
      <Loading type="card" />
      <Loading type="card" />
    </div>
    <p v-else-if="statsError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ statsError }}</p>
    <UsageStats v-if="activeTab === 'overview' && !statsLoading && !statsError" hide-period-selector :period="period" :set-period="(v) => (period = v)" :stats="stats" :providers="providers" :sort-by="sortBy" :sort-order="sortOrder" @toggle-sort="toggleSort" @update:period="(v) => (period = v)" />

    <RequestLogger v-else-if="activeTab === 'logs'" :logs="logs" :loading="logsLoading" :on-refresh="loadLogs" />

    <RequestDetailsTab v-else-if="activeTab === 'details'" />

  </div>
</template>
