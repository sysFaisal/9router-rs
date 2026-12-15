<!-- ponytail: port dari 9router ProviderLimits/index.js. Connections dari GET /api/connections; quota per-connection GET /api/usage/{id} (+?force=1 saat refresh) diparsing parseQuotaData (utils.vue). visibility codex GET+PUT /api/settings rollback; toggle PUT /api/connections/{id} rollback. Reset POST claude-reset (grantId) / POST codex-reset-credits; delete DELETE /api/providers/{id}; bulk PUT /api/providers/{id} {isActive}; edit via shared EditConnectionModal (onSave PUT /api/providers/{id}); auto-ping via shared AutoPingScheduleModal (PATCH /api/settings di modal + state lokal); auto-refresh polling REFRESH_INTERVAL_MS + countdown detik, dibersihkan onUnmounted. Pagination footer lokal setara asal. -->
<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import QuotaTable from "./QuotaTable.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import UsageCredentialModal from "./UsageCredentialModal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import EditConnectionModal from "@/shared/components/EditConnectionModal.vue";
import AutoPingScheduleModal from "@/app/(dashboard)/dashboard/providers/[id]/AutoPingScheduleModal.vue";
import {
  parseQuotaData,
  REFRESH_INTERVAL_MS,
  CLAUDE_REFRESH_INTERVAL_MS,
  AUTO_REFRESH_STORAGE_KEY,
  filterQuotasByVisibility,
  getHiddenQuotaRows,
  getQuotaVisibilityKey,
  getConnectionLabel,
  getEarliestQuotaResetTime,
  getQuotaAvailability,
  sortVisibleConnections,
  getConnectionsEmptyMessage,
  getConnectionsPaginationSummary,
  ACCOUNT_PAGE_SIZE_OPTIONS,
  ACCOUNT_PAGE_SIZE_MAX,
  ACCOUNT_FILTER_OPTIONS,
  QUOTA_SORT_OPTIONS,
  CONNECTIONS_PAGE_SIZE,
} from "./utils.vue";

// ponytail: nama provider fallback hanya untuk id yang tidak ada di katalog
// backend; nama utama dari GET /api/providers/catalog (loadCatalogNames).
const AI_PROVIDER_NAMES = {};
async function loadCatalogNames() {
  try {
    const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
    for (const pr of data.providers) {
      if (pr && String(pr.id || "").trim()) AI_PROVIDER_NAMES[String(pr.id)] = String(pr.name || pr.id);
    }
  } catch (e) {
    connectionsError.value = connectionsError.value || (e?.message || "Failed to load providers");
  }
}

const USAGE_CREDENTIALS = {
  "opendesign-go": {
    title: "Control Key",
    prompt: "Quota needs the Control Key (vela_ctrl_...), which the web console never shows. Sign in on the provider page to get it automatically, or paste a key you already have.",
    helpUrl: "/dashboard/providers/opendesign-go",
    helpLabel: "Open provider page to sign in",
    fields: [
      { key: "opendesignControlKey", label: "Control Key", placeholder: "vela_ctrl_...", secret: true, required: true },
      { key: "opendesignWorkspaceId", label: "Workspace ID", placeholder: "c9cvnjeqq8watiii2r7p3k6g", hint: "Optional. Only needed when this Control Key can see more than one workspace." },
    ],
  },
};

const connections = ref([]);
const quotaData = ref({});
const connectionsError = ref("");
const connectionsLoading = ref(false);
function connFromApiQuota(v) {
  if (!v || typeof v !== "object" || typeof v.id !== "string") return null;
  return {
    id: v.id,
    provider: typeof v.provider === "string" ? v.provider : "",
    name: typeof v.name === "string" ? v.name : "",
    email: typeof v.email === "string" ? v.email : "",
    authType: typeof v.authType === "string" ? v.authType.toLowerCase() : "",
    isActive: v.isActive === undefined || v.isActive === null ? true : v.isActive,
    testStatus: typeof v.testStatus === "string" ? v.testStatus : undefined,
    providerSpecificData: v.providerSpecificData && typeof v.providerSpecificData === "object" ? v.providerSpecificData : {},
    quotas: Array.isArray(v.quotas) ? v.quotas : [],
  };
}
const quotaLoading = ref({});
const quotaErrors = ref({});
const refreshingAll = ref(false);
const deletingId = ref(null);
const togglingId = ref(null);
const bulkToggling = ref(false);
const tickCountRef = ref(0);
let refreshInterval = null;
let countdownInterval = null;

async function fetchQuota(connectionId, provider, { force = false } = {}) {
  if (!connectionId) return;
  quotaLoading.value = { ...quotaLoading.value, [connectionId]: true };
  quotaErrors.value = { ...quotaErrors.value, [connectionId]: null };
  try {
    const res = await fetch(`/api/usage/${encodeURIComponent(connectionId)}${force ? "?force=1" : ""}`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.status === 404) return;
    if (res.status === 401) {
      quotaData.value = { ...quotaData.value, [connectionId]: { quotas: [], message: data.error || res.statusText || null, plan: null, raw: data } };
      return;
    }
    if (!res.ok) throw new Error(data.error || data.message || `HTTP ${res.status}`);
    quotaData.value = {
      ...quotaData.value,
      [connectionId]: { quotas: parseQuotaData(provider, data), plan: data.plan || null, message: data.message || null, raw: data },
    };
  } catch (error) {
    quotaErrors.value = { ...quotaErrors.value, [connectionId]: error?.message || "Failed to fetch quota" };
  } finally {
    quotaLoading.value = { ...quotaLoading.value, [connectionId]: false };
  }
}

async function refreshProvider(connectionId, provider) {
  await fetchQuota(connectionId, provider, { force: true });
}

async function refreshAll(force = false) {
  if (refreshingAll.value) return;
  refreshingAll.value = true;
  countdown.value = Math.round(REFRESH_INTERVAL_MS / 1000);
  const tick = (tickCountRef.value += 1);
  const claudeEvery = Math.max(1, Math.round(CLAUDE_REFRESH_INTERVAL_MS / REFRESH_INTERVAL_MS));
  const shouldFetch = (conn) => force || conn.provider !== "claude" || tick % claudeEvery === 0;
  try {
    await fetchQuotaConnections();
    const visible = connections.value;
    const keep = new Set(visible.map((c) => c.id));
    quotaData.value = Object.fromEntries(Object.entries(quotaData.value).filter(([id]) => keep.has(id)));
    await Promise.all(visible.filter(shouldFetch).map((conn) => fetchQuota(conn.id, conn.provider, { force })));
  } catch (error) {
    connectionsError.value = error?.message || "Failed to refresh";
  } finally {
    refreshingAll.value = false;
  }
}

function connectionsResponseError(data, status) {
  return data?.error ? String(data.error) : `HTTP ${status}`;
}
async function fetchQuotaConnections() {
  connectionsLoading.value = true;
  connectionsError.value = "";
  try {
    const res = await fetch("/api/connections", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(connectionsResponseError(data, res.status));
    if (!Array.isArray(data)) throw new Error("Invalid connections response");
    connections.value = data.map(connFromApiQuota).filter(Boolean);
    const seeded = {};
    for (const c of connections.value) {
      if (c.quotas?.length) seeded[c.id] = { quotas: c.quotas, plan: null, message: null, raw: null };
    }
    quotaData.value = seeded;
    await Promise.all(connections.value.map((conn) => fetchQuota(conn.id, conn.provider)));
  } catch (error) {
    connectionsError.value = error?.message || "Failed to load providers";
  } finally {
    connectionsLoading.value = false;
  }
}
async function fetchQuotaVisibility() {
  try {
    const res = await fetch("/api/settings", { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (!v || typeof v !== "object" || Array.isArray(v)) return;
    const hidden = v.quotaVisibility?.codex?.hidden;
    if (Array.isArray(hidden)) {
      quotaVisibility.value = { ...quotaVisibility.value, codex: { hidden: hidden.filter((x) => typeof x === "string") } };
    }
    if (v.quotaVisibility && typeof v.quotaVisibility === "object") {
      for (const [prov, vis] of Object.entries(v.quotaVisibility)) {
        if (vis && Array.isArray(vis.hidden)) {
          quotaVisibility.value = { ...quotaVisibility.value, [prov]: { hidden: vis.hidden.filter((x) => typeof x === "string") } };
        }
      }
    }
    autoPingConfigs.value = {
      claude: v.claudeAutoPing && typeof v.claudeAutoPing === "object" ? v.claudeAutoPing : { connections: {}, schedules: {} },
      codex: v.codexAutoPing && typeof v.codexAutoPing === "object" ? v.codexAutoPing : { connections: {}, schedules: {} },
    };
  } catch (e) {
    connectionsError.value = connectionsError.value || (e?.message || "Failed to load settings");
  }
}
const autoRefresh = ref(true);
const countdown = ref(60);
const hasHydratedAutoRefresh = ref(false);
onMounted(() => {
  loadCatalogNames();
  fetchQuotaConnections();
  fetchQuotaVisibility();
  try {
    const stored = window.localStorage.getItem(AUTO_REFRESH_STORAGE_KEY);
    autoRefresh.value = stored === null ? true : stored === "true";
    hasHydratedAutoRefresh.value = true;
  } catch {
    hasHydratedAutoRefresh.value = true;
  }
});


watch(autoRefresh, (on) => {
  if (!hasHydratedAutoRefresh.value) return;
  try { window.localStorage.setItem(AUTO_REFRESH_STORAGE_KEY, String(on)); } catch { /* best-effort */ }
});

function stopAutoRefreshTimers() {
  if (refreshInterval) { clearInterval(refreshInterval); refreshInterval = null; }
  if (countdownInterval) { clearInterval(countdownInterval); countdownInterval = null; }
}

watch([autoRefresh, hasHydratedAutoRefresh], ([on, hydrated]) => {
  stopAutoRefreshTimers();
  if (!hydrated || !on) return;
  refreshInterval = setInterval(() => { refreshAll(); }, REFRESH_INTERVAL_MS);
  countdownInterval = setInterval(() => {
    countdown.value = countdown.value <= 1 ? Math.round(REFRESH_INTERVAL_MS / 1000) : countdown.value - 1;
  }, 1000);
});

onUnmounted(() => {
  stopAutoRefreshTimers();
});
const autoPingConfigs = ref({
  claude: { connections: {}, schedules: {} },
  codex: { connections: {}, schedules: {} },
});
const quotaVisibility = ref({ codex: { hidden: [] } });

const providerFilter = ref("all");
const accountFilter = ref("all");
const quotaSortMode = ref("default");
const expiringFirst = ref(false);
const providerMenuOpen = ref(false);
const page = ref(1);
const pageSize = ref(CONNECTIONS_PAGE_SIZE);
const customPageSizeInput = ref(String(CONNECTIONS_PAGE_SIZE));

const showEditModal = ref(false);
const selectedConnection = ref(null);
const usageCredentialConnection = ref(null);
const scheduleConnection = ref(null);
const resetConfirmState = ref(null);
const resetCreditsState = ref(null);
const resettingLimitId = ref(null);

const { copied, copy } = useCopyToClipboard();

// Maps the stored providerSpecificData.authMethod to a human label for Kiro.
const KIRO_METHOD_LABELS = {
  "builder-id": "AWS Builder ID",
  idc: "IAM Identity Center",
  google: "Google",
  github: "GitHub",
  imported: "Imported Token",
  api_key: "API Key",
};

const AUTO_PING_SETTINGS_KEYS = {
  claude: "claudeAutoPing",
  codex: "codexAutoPing",
};

const AUTO_PING_TOOLTIPS = {
  claude: "When your 5h quota runs out, auto-sends a request the moment it resets so a new window starts right away.",
  codex: "Auto-starts the next 5h Codex window after reset by sending a tiny request. Consumes a small amount of quota.",
};

const CLAUDE_RESET_LIMIT_NAMES = {
  five_hour: "session",
  seven_day: "weekly",
  seven_day_overage_included: "weekly",
  seven_day_opus: "Opus weekly",
  seven_day_sonnet: "Sonnet weekly",
};

function kiroMethodLabel(conn) {
  const m = conn.providerSpecificData?.authMethod;
  if (m && KIRO_METHOD_LABELS[m]) return KIRO_METHOD_LABELS[m];
  return conn.authType === "api_key" ? "API Key" : "OAuth";
}

function getConnectionSecondaryLabel(connection) {
  if (connection.name?.trim() && connection.email?.trim() && connection.name.trim() !== connection.email.trim()) {
    return connection.email.trim();
  }
  if (connection.name?.trim() && connection.displayName?.trim() && connection.name.trim() !== connection.displayName.trim()) {
    return connection.displayName.trim();
  }
  return null;
}

// Region is stored for builder-id/idc/api_key flows; social flows omit it.
function kiroRegion(conn) {
  const r = conn.providerSpecificData?.region;
  if (r) return r;
  const arn = conn.providerSpecificData?.profileArn;
  const seg = typeof arn === "string" ? arn.split(":")[3] : "";
  return seg || "";
}

function getCodexResetCreditCount(quota) {
  const value = quota?.raw?.resetCredits?.availableCount;
  const count = typeof value === "number" ? value : Number(value);
  return Number.isFinite(count) ? Math.max(0, count) : 0;
}

function formatClaudeResetClears(clears) {
  const names = [...new Set((clears || []).map((c) => CLAUDE_RESET_LIMIT_NAMES[c]).filter(Boolean))];
  return names.length ? `${names.join(" + ")} limits` : "limits";
}

function claudeGrantStatus(grant) {
  if (grant.resetsLeft <= 0) return "used";
  if (grant.paused) return "paused";
  if (grant.endsAt && new Date(grant.endsAt).getTime() <= Date.now()) return "expired";
  if (grant.usableNow) return "usable now";
  if (grant.startsAt && new Date(grant.startsAt).getTime() > Date.now()) return "not started";
  return grant.useRequiresLimit ? "at limit only" : "unavailable";
}

function providerLabel(providerId) {
  return AI_PROVIDER_NAMES[providerId] || providerId;
}

function formatCreditDate(value) {
  if (!value) return "N/A";
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return "N/A";
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function formatTimeRemaining(value) {
  if (!value) return "N/A";
  const diffMs = new Date(value).getTime() - Date.now();
  if (!Number.isFinite(diffMs)) return "N/A";
  if (diffMs <= 0) return "Expired";
  const totalHours = Math.ceil(diffMs / (60 * 60 * 1000));
  const days = Math.floor(totalHours / 24);
  const hours = totalHours % 24;
  return days > 0 ? `${days}d ${hours}h` : `${hours}h`;
}

// ─── Local-only handlers (ponytail: no fetch, no fake success) ───────────────
function handleHideQuota(provider, quota) {
  const key = getQuotaVisibilityKey(quota);
  if (!provider || !key) return;
  const previous = quotaVisibility.value;
  const providerVisibility = previous[provider] || {};
  const hidden = new Set(providerVisibility.hidden || []);
  hidden.add(key);
  if (provider === "antigravity") {
    if (key === "gemini") {
      for (const k of hidden) {
        if (k.startsWith("gemini-") && !k.includes("image")) hidden.delete(k);
      }
    } else if (key === "claude") {
      for (const k of hidden) {
        if (k.startsWith("claude-")) hidden.delete(k);
      }
    }
  }
  // ponytail: visibility codex kini PUT /api/settings nyata dengan rollback snapshot (pola quota.rs Leptos); provider lain tetap lokal.
  quotaVisibility.value = {
    ...previous,
    [provider]: { ...providerVisibility, hidden: [...hidden] },
  };
  if (provider === "codex") {
    const nextHidden = [...hidden];
    fetch("/api/settings", {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ quotaVisibility: { codex: { hidden: nextHidden } } }),
    })
      .then((r) => {
        if (!r.ok) throw new Error("visibility failed");
      })
      .catch(() => {
        quotaVisibility.value = previous;
      });
  }
}

function handleShowQuota(provider, quota) {
  const key = getQuotaVisibilityKey(quota);
  if (!provider || !key) return;
  const previous = quotaVisibility.value;
  const providerVisibility = previous[provider] || {};
  const hidden = new Set(providerVisibility.hidden || []);
  hidden.delete(key);
  if (provider === "antigravity") {
    if (key === "gemini") {
      for (const k of hidden) {
        if (k.startsWith("gemini-") && !k.includes("image")) hidden.delete(k);
      }
    } else if (key === "claude") {
      for (const k of hidden) {
        if (k.startsWith("claude-")) hidden.delete(k);
      }
    }
  }
  quotaVisibility.value = {
    ...previous,
    [provider]: { ...providerVisibility, hidden: [...hidden] },
  };
  if (provider === "codex") {
    const nextHidden = [...hidden];
    fetch("/api/settings", {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ quotaVisibility: { codex: { hidden: nextHidden } } }),
    })
      .then((r) => {
        if (!r.ok) throw new Error("visibility failed");
      })
      .catch(() => {
        quotaVisibility.value = previous;
      });
  }
}

function handleViewClaudeResets(connection, resetCredits) {
  resetCreditsState.value = { connection, loading: false, error: null, data: { kind: "claude", ...resetCredits } };
}

async function handleViewCodexResetCredits(connection) {
  resetCreditsState.value = { connection, loading: true, error: null, data: null };
  try {
    const res = await fetch(`/api/usage/${encodeURIComponent(connection.id)}/codex-reset-credits`, { credentials: "same-origin", cache: "no-store" });
    const result = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(result.error || result.message || "Failed to load Codex reset credits");
    const credits = Array.isArray(result.credits) ? [...result.credits] : [];
    credits.sort((a, b) => {
      const aTime = a.expiresAt ? new Date(a.expiresAt).getTime() : Number.POSITIVE_INFINITY;
      const bTime = b.expiresAt ? new Date(b.expiresAt).getTime() : Number.POSITIVE_INFINITY;
      return aTime - bTime;
    });
    resetCreditsState.value = { connection, loading: false, error: null, data: { ...result, credits } };
  } catch (error) {
    resetCreditsState.value = { connection, loading: false, error: error?.message || "Failed to load Codex reset credits", data: null };
  }
}

async function onResetConfirm() {
  const state = resetConfirmState.value;
  if (!state?.connection?.id || resettingLimitId.value) return;
  const conn = state.connection;
  resettingLimitId.value = conn.id;
  quotaErrors.value = { ...quotaErrors.value, [conn.id]: null };
  try {
    const res = conn.provider === "claude"
      ? await fetch(`/api/usage/${encodeURIComponent(conn.id)}/claude-reset`, {
          method: "POST",
          credentials: "same-origin",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ grantId: quotaData.value[conn.id]?.raw?.resetCredits?.nextGrantId }),
        })
      : await fetch(`/api/usage/${encodeURIComponent(conn.id)}/codex-reset-credits`, { method: "POST", credentials: "same-origin" });
    const result = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(result.message || result.error || result.code || "Failed to reset limit");
    resetConfirmState.value = null;
    await fetchQuota(conn.id, conn.provider, { force: true });
  } catch (error) {
    quotaErrors.value = { ...quotaErrors.value, [conn.id]: error?.message || "Failed to reset limit" };
    resetConfirmState.value = null;
  } finally {
    resettingLimitId.value = null;
  }
}

async function onEditSave(payload) {
  const conn = selectedConnection.value;
  if (!conn?.id) return;
  const res = await fetch(`/api/providers/${encodeURIComponent(conn.id)}`, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!res.ok) {
    const data = await res.json().catch(() => ({}));
    throw new Error(data.error || `Failed to save connection (${res.status})`);
  }
  await fetchQuotaConnections();
  showEditModal.value = false;
  selectedConnection.value = null;
  await fetchQuota(conn.id, conn.provider);
}

function onScheduleSave(result) {
  const conn = scheduleConnection.value;
  if (conn) {
    const provider = conn.provider;
    const prev = autoPingConfigs.value[provider] || {};
    autoPingConfigs.value = {
      ...autoPingConfigs.value,
      [provider]: {
        ...prev,
        connections: { ...(prev.connections || {}), [conn.id]: result.reactive },
        schedules: { ...(prev.schedules || {}), [conn.id]: result.schedule },
      },
    };
  }
  scheduleConnection.value = null;
}

async function onUsageCredentialSaved() {
  const conn = usageCredentialConnection.value;
  if (conn?.id) await fetchQuota(conn.id, conn.provider, { force: true });
  usageCredentialConnection.value = null;
}

async function handleDeleteConnection(conn) {
  const id = conn?.id;
  if (!id || deletingId.value) return;
  if (typeof window !== "undefined" && !window.confirm("Delete this connection?")) return;
  deletingId.value = id;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const nextQuota = { ...quotaData.value };
    delete nextQuota[id];
    quotaData.value = nextQuota;
    await fetchQuotaConnections();
  } catch (error) {
    connectionsError.value = error?.message || "Failed to delete connection";
  } finally {
    deletingId.value = null;
  }
}

async function bulkSetActive(ids, isActive) {
  if (!ids.length || bulkToggling.value) return;
  bulkToggling.value = true;
  try {
    await Promise.all(ids.map((id) => fetch(`/api/providers/${encodeURIComponent(id)}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ isActive }),
    })));
    await fetchQuotaConnections();
  } catch (error) {
    connectionsError.value = error?.message || "Failed to update connections";
  } finally {
    bulkToggling.value = false;
  }
}

function isConnectionDepleted(conn) {
  const quotas = quotaData.value[conn.id]?.quotas;
  if (!quotas?.length) return false;
  return quotas.some((q) => q.total > 0 && (q.used / q.total) * 100 >= 95);
}

function handleDisableDepleted() {
  bulkSetActive(sortedConnections.value.filter((c) => (c.isActive ?? true) && isConnectionDepleted(c)).map((c) => c.id), false);
}

function handleEnableAvailable() {
  bulkSetActive(sortedConnections.value.filter((c) => !(c.isActive ?? true) && !isConnectionDepleted(c)).map((c) => c.id), true);
}

// Toggle connection nyata: PUT /api/connections/{id} {isActive} dengan rollback snapshot (pola providers/page.vue handleToggleProvider).
async function handleToggleConnection(conn, nextActive) {
  if (!conn?.id || typeof nextActive !== "boolean" || togglingId.value) return;
  togglingId.value = conn.id;
  const snapshot = connections.value;
  connections.value = connections.value.map((c) => (c.id === conn.id ? { ...c, isActive: nextActive } : c));
  try {
    const res = await fetch(`/api/connections/${encodeURIComponent(conn.id)}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ isActive: nextActive }),
    });
    if (!res.ok) throw new Error("toggle failed");
    fetchQuotaConnections();
  } catch {
    connections.value = snapshot;
  } finally {
    togglingId.value = null;
  }
}

function autoPingTooltip(conn) {
  const cfg = autoPingConfigs.value[conn.provider] || {};
  const isReactive = cfg.connections?.[conn.id] === true;
  const schedule = cfg.schedules?.[conn.id];
  const isSchedule = schedule?.enabled === true;
  const activeModes = [];
  if (isReactive) activeModes.push("On reset");
  if (isSchedule) activeModes.push("Scheduled (active)");
  if (activeModes.length > 0) {
    return `Auto-ping active: ${activeModes.join(" + ")}. Click to configure.`;
  }
  return conn.provider === "codex"
    ? "Auto-starts the next 5h Codex window after reset or on schedule. Click to configure."
    : "Auto-starts a new window on quota reset or fixed schedule. Click to configure.";
}

const providerOptions = computed(() => [...new Set(connections.value.map((c) => c.provider))]);

const filteredConnections = computed(() => {
  let list = connections.value;
  if (providerFilter.value !== "all") list = list.filter((c) => c.provider === providerFilter.value);
  if (accountFilter.value === "active") list = list.filter((c) => c.isActive !== false);
  else if (accountFilter.value === "inactive") list = list.filter((c) => c.isActive === false);
  return list;
});

const sortedConnections = computed(() =>
  sortVisibleConnections(
    filteredConnections.value,
    quotaData.value,
    expiringFirst.value,
    providerFilter.value,
    quotaSortMode.value,
  ),
);

const pagedConnections = computed(() => {
  const start = (page.value - 1) * pageSize.value;
  return sortedConnections.value.slice(start, start + pageSize.value);
});

const depletedIds = computed(() =>
  sortedConnections.value
    .filter((conn) => conn.isActive !== false && getQuotaAvailability(quotaData.value[conn.id]?.quotas) === "depleted")
    .map((conn) => conn.id),
);
const availableIds = computed(() =>
  sortedConnections.value
    .filter((conn) => conn.isActive === false && getQuotaAvailability(quotaData.value[conn.id]?.quotas) === "available")
    .map((conn) => conn.id),
);
const hasQuotaReset = computed(() => sortedConnections.value.some((conn) => Number.isFinite(getEarliestQuotaResetTime(quotaData.value[conn.id]?.quotas))));

const selectedProviderLabel = computed(() =>
  providerFilter.value === "all" ? "All providers" : providerLabel(providerFilter.value),
);
const hasEligibleConnections = computed(() => connections.value.length > 0);
const hasVisibleConnections = computed(() => sortedConnections.value.length > 0);
const emptyState = computed(() =>
  getConnectionsEmptyMessage(
    {
      eligibleConnections: connections.value.length,
      providerFilteredConnections: filteredConnections.value.length,
    },
    providerFilter.value,
    accountFilter.value,
  ),
);

const pagination = computed(() => ({
  page: page.value,
  pageSize: pageSize.value,
  total: sortedConnections.value.length,
  totalPages: Math.max(1, Math.ceil(sortedConnections.value.length / pageSize.value)),
}));
const connectionsPageSummary = computed(() => getConnectionsPaginationSummary(pagination.value));
const isCustomPageSize = computed(() => !ACCOUNT_PAGE_SIZE_OPTIONS.includes(pageSize.value));

function setProviderFilterValue(value) {
  if (value !== providerFilter.value) page.value = 1;
  providerFilter.value = value;
  providerMenuOpen.value = false;
}

function onAccountFilterChange(event) {
  const nextValue = event.target.value;
  if (nextValue !== accountFilter.value) page.value = 1;
  accountFilter.value = nextValue;
}

function applyPageSize(nextPageSize) {
  page.value = 1;
  pageSize.value = nextPageSize;
  customPageSizeInput.value = String(nextPageSize);
}

function onCustomPageSizeCommit() {
  const parsedValue = Number.parseInt(customPageSizeInput.value, 10);
  if (!Number.isFinite(parsedValue)) {
    customPageSizeInput.value = String(pageSize.value);
    return;
  }
  const nextPageSize = Math.min(ACCOUNT_PAGE_SIZE_MAX, Math.max(1, parsedValue));
  applyPageSize(nextPageSize);
}
</script>

<template>
  <div v-if="connectionsLoading" class="py-8 text-center text-sm text-text-muted">Loading providers...</div>
  <div v-else-if="connectionsError" role="alert" class="rounded-lg border border-red-300 dark:border-red-800 px-3 py-2 text-center text-sm text-red-700 dark:text-red-400">
    {{ connectionsError }}
  </div>
  <div v-else-if="!hasEligibleConnections" class="space-y-6">
    <Card padding="lg">
      <div class="py-12 text-center">
        <span class="material-symbols-outlined text-[64px] text-text-muted opacity-20">cloud_off</span>
        <h3 class="mt-4 text-lg font-semibold text-text-primary">No Providers Connected</h3>
        <p class="mx-auto mt-2 max-w-md text-sm text-text-muted">
          Connect to providers with OAuth to track your API quota limits and usage.
        </p>
      </div>
    </Card>
  </div>

  <div v-else-if="!hasVisibleConnections" class="space-y-6">
    <Card padding="lg">
      <div class="py-12 text-center">
        <span class="material-symbols-outlined text-[64px] text-text-muted opacity-20">{{ emptyState.icon }}</span>
        <h3 class="mt-4 text-lg font-semibold text-text-primary">{{ emptyState.title }}</h3>
        <p class="mx-auto mt-2 max-w-md text-sm text-text-muted">{{ emptyState.description }}</p>
      </div>
    </Card>
  </div>

  <div v-else class="space-y-6">
    <!-- Header Controls -->
    <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-end">
      <div class="flex flex-wrap items-center gap-1.5">
        <div class="relative">
          <button
            type="button"
            class="flex h-9 items-center justify-between gap-1.5 rounded-full px-3 text-xs text-text-primary lg-inset transition-colors hover:bg-black/5 dark:hover:bg-white/10"
            aria-haspopup="menu"
            :aria-expanded="providerMenuOpen"
            title="Filter quota providers"
            @click="providerMenuOpen = !providerMenuOpen"
          >
            <span class="flex min-w-0 items-center gap-1.5">
              <span v-if="providerFilter === 'all'" class="material-symbols-outlined text-text-muted" style="font-size: 16px">apps</span>
              <ProviderIcon
                v-else
                :src="`/providers/${providerFilter}.png`"
                :alt="providerFilter"
                :size="18"
                class-name="size-[18px] rounded object-contain"
                :fallback-text="providerFilter.slice(0, 2).toUpperCase()"
              />
              <span class="hidden truncate lg:inline">{{ selectedProviderLabel }}</span>
            </span>
            <span class="material-symbols-outlined text-text-muted" style="font-size: 12px">expand_more</span>
          </button>

          <template v-if="providerMenuOpen">
            <button
              type="button"
              class="fixed inset-0 z-30 bg-transparent"
              aria-label="Close provider filter"
              @click="providerMenuOpen = false"
            />
            <div class="absolute left-0 z-40 mt-2 w-64 overflow-hidden rounded-[16px] lg-menu lg-materialize p-1.5 sm:w-72">
              <button
                type="button"
                :class="`flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm transition-colors ${providerFilter === 'all' ? 'bg-primary/10 text-primary' : 'text-text-primary hover:bg-black/5 dark:hover:bg-white/10'}`"
                @click="setProviderFilterValue('all')"
              >
                <span class="material-symbols-outlined text-[22px]">apps</span>
                <span class="font-medium">All providers</span>
                <span v-if="providerFilter === 'all'" class="material-symbols-outlined ml-auto text-[20px]">check</span>
              </button>
              <div class="my-1 h-px bg-black/10 dark:bg-white/10" />
              <div class="max-h-72 overflow-y-auto pr-1">
                <button
                  v-for="provider in providerOptions"
                  :key="provider"
                  type="button"
                  :class="`flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm transition-colors ${providerFilter === provider ? 'bg-primary/10 text-primary' : 'text-text-primary hover:bg-black/5 dark:hover:bg-white/10'}`"
                  @click="setProviderFilterValue(provider)"
                >
                  <ProviderIcon
                    :src="`/providers/${provider}.png`"
                    :alt="provider"
                    :size="24"
                    class-name="size-6 rounded-md object-contain"
                    :fallback-text="provider.slice(0, 2).toUpperCase()"
                  />
                  <span class="font-medium">{{ providerLabel(provider) }}</span>
                  <span v-if="providerFilter === provider" class="material-symbols-outlined ml-auto text-[20px]">check</span>
                </button>
              </div>
            </div>
          </template>
        </div>

        <div class="relative">
          <span class="material-symbols-outlined pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-text-muted" style="font-size: 16px">account_circle</span>
          <select
            :value="accountFilter"
            class="h-9 rounded-full pl-9 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
            aria-label="Filter accounts by status"
            @change="onAccountFilterChange"
          >
            <option v-for="option in ACCOUNT_FILTER_OPTIONS" :key="option.value" :value="option.value">{{ option.label }}</option>
          </select>
        </div>

        <select
          v-if="providerFilter === 'codex'"
          v-model="quotaSortMode"
          class="h-9 rounded-full px-3 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
          aria-label="Sort Codex quotas by remaining"
        >
          <option v-for="option in QUOTA_SORT_OPTIONS" :key="option.value" :value="option.value">{{ option.label }}</option>
        </select>

        <button
          type="button"
          :disabled="!expiringFirst && !hasQuotaReset"
          :aria-pressed="expiringFirst"
          :class="`flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs transition-colors ${expiringFirst ? 'border border-amber-500/40 bg-amber-500/10 text-amber-600 dark:text-amber-400' : 'text-text-muted lg-inset hover:text-text-primary'}`"
          title="Sort accounts by earliest quota reset time"
          @click="expiringFirst = !expiringFirst"
        >
          <span class="material-symbols-outlined" style="font-size: 16px">hourglass_top</span>
          <span class="hidden sm:inline">Expiring first</span>
        </button>

        <!-- Bulk: disable depleted -->
        <button
          type="button"
          :disabled="!depletedIds.length || bulkToggling"
          class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-red-500 lg-inset transition-colors disabled:opacity-50"
          title="Disable connections with depleted quota on the current page"
          @click="handleDisableDepleted"
        >
          <span class="material-symbols-outlined" style="font-size: 16px">block</span>
          <span class="hidden sm:inline">Turn off Empty</span>
        </button>

        <!-- Bulk: enable available -->
        <button
          type="button"
          :disabled="!availableIds.length || bulkToggling"
          class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-emerald-500 lg-inset transition-colors disabled:opacity-50"
          title="Enable connections that still have quota on the current page"
          @click="handleEnableAvailable"
        >
          <span class="material-symbols-outlined" style="font-size: 16px">check_circle</span>
          <span class="hidden sm:inline">Turn on Available</span>
        </button>

        <!-- Auto-refresh toggle (ponytail: visual lokal saja, countdown statis tanpa polling) -->
        <button
          type="button"
          class="flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs text-text-muted transition-colors hover:text-text-primary lg-inset"
          :title="autoRefresh ? 'Disable auto-refresh' : 'Enable auto-refresh'"
          @click="autoRefresh = !autoRefresh"
        >
          <span class="material-symbols-outlined" :class="autoRefresh ? 'text-primary' : 'text-text-muted'" style="font-size: 16px">
            {{ autoRefresh ? "toggle_on" : "toggle_off" }}
          </span>
          <span class="hidden text-text-primary sm:inline">Auto-refresh</span>
          <span v-if="autoRefresh" class="text-[10px] tabular-nums text-text-muted">({{ countdown }}s)</span>
        </button>

        <!-- Refresh all button -->
        <button
          type="button"
          class="flex size-9 shrink-0 items-center justify-center rounded-full text-text-primary transition-colors hover:bg-black/5 lg-inset disabled:opacity-50 dark:hover:bg-white/5"
          title="Refresh all"
          aria-label="Refresh all"
          :disabled="refreshingAll"
          @click="refreshAll(true)"
        >
          <span class="material-symbols-outlined" :class="refreshingAll ? 'animate-spin' : ''" style="font-size: 16px">refresh</span>
        </button>
      </div>
    </div>

    <div v-if="expiringFirst" class="rounded-xl border border-amber-500/20 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
      Expiring-first currently reorders accounts inside the current page.
      Cross-page ordering still follows backend pagination.
    </div>

    <!-- Provider cards: 2 columns, compact -->
    <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
      <Card
        v-for="conn in pagedConnections"
        :key="conn.id"
        padding="none"
        :class-name="`min-w-0 ${conn.isActive === false ? 'opacity-60' : ''}`"
      >
        <div class="border-b border-black/10 px-3 py-2 dark:border-white/10">
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <div class="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-md">
                <ProviderIcon
                  :src="`/providers/${conn.provider}.png`"
                  :alt="conn.provider"
                  :size="32"
                  class-name="object-contain"
                  :fallback-text="conn.provider?.slice(0, 2).toUpperCase() || 'PR'"
                />
              </div>
              <div class="min-w-0">
                <h3 class="truncate text-sm font-semibold text-text-primary">{{ providerLabel(conn.provider) }}</h3>
                <p v-if="getConnectionLabel(conn)" class="truncate text-xs text-text-muted">{{ getConnectionLabel(conn) }}</p>
                <p v-if="getConnectionSecondaryLabel(conn)" class="truncate text-[11px] text-text-muted/80">{{ getConnectionSecondaryLabel(conn) }}</p>
                <div v-if="conn.provider === 'kiro'" class="mt-1 flex flex-wrap items-center gap-1">
                  <span class="rounded-full bg-brand-500/10 px-2 py-0.5 text-[10px] font-semibold text-brand-600 dark:text-brand-300">
                    {{ kiroMethodLabel(conn) }}
                  </span>
                  <span v-if="kiroRegion(conn)" class="rounded-full bg-blue-500/10 px-2 py-0.5 text-[10px] font-semibold text-blue-600 dark:text-blue-400">
                    {{ kiroRegion(conn) }}
                  </span>
                  <span
                    :class="`rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                      conn.isActive === false
                        ? 'bg-surface-2 text-text-muted'
                        : conn.testStatus === 'active' || conn.testStatus === 'success'
                          ? 'bg-green-500/10 text-green-700 dark:text-green-400'
                          : conn.testStatus === 'error' || conn.testStatus === 'expired' || conn.testStatus === 'unavailable'
                            ? 'bg-red-500/10 text-red-600 dark:text-red-400'
                            : 'bg-surface-2 text-text-muted'
                    }`"
                  >
                    {{ conn.isActive === false ? "disabled" : conn.testStatus || "unknown" }}
                  </span>
                  <button
                    v-if="conn.providerSpecificData?.profileArn"
                    type="button"
                    :title="conn.providerSpecificData.profileArn"
                    class="inline-flex max-w-full items-center gap-1 rounded-full border border-border-subtle px-2 py-0.5 text-[10px] text-text-muted transition-colors hover:text-primary"
                    @click="copy(conn.providerSpecificData.profileArn, conn.id)"
                  >
                    <span class="material-symbols-outlined text-[12px]">{{ copied === conn.id ? "check" : "content_copy" }}</span>
                    <code class="truncate font-mono">{{ conn.providerSpecificData.profileArn }}</code>
                  </button>
                </div>
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-1">
              <template v-if="conn.provider === 'codex' || quotaData[conn.id]?.raw?.resetCredits">
                <button
                  type="button"
                  :disabled="getCodexResetCreditCount(quotaData[conn.id]) <= 0"
                  :aria-label="getCodexResetCreditCount(quotaData[conn.id]) > 0 ? `Use one ${conn.provider === 'codex' ? 'Codex reset credit' : 'Claude limit reset'}. ${getCodexResetCreditCount(quotaData[conn.id])} available.` : `No ${conn.provider === 'codex' ? 'Codex reset credit' : 'Claude limit reset'}s available`"
                  :title="getCodexResetCreditCount(quotaData[conn.id]) > 0 ? (quotaData[conn.id]?.raw?.resetCredits?.expiresAt ? `Use your reset now (${getCodexResetCreditCount(quotaData[conn.id])} left, use by ${formatCreditDate(quotaData[conn.id].raw.resetCredits.expiresAt)}) · refills ${formatClaudeResetClears(quotaData[conn.id].raw.resetCredits.clears)}` : `Use one ${conn.provider === 'codex' ? 'Codex reset credit' : 'Claude limit reset'}. Available: ${getCodexResetCreditCount(quotaData[conn.id])}`) : `No ${conn.provider === 'codex' ? 'Codex reset credit' : 'Claude limit reset'}s available`"
                  :class="`flex h-8 min-w-10 items-center justify-center gap-1 rounded-lg border px-2 text-[11px] font-medium tabular-nums transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary/60 disabled:cursor-not-allowed disabled:opacity-60 ${getCodexResetCreditCount(quotaData[conn.id]) > 0 ? 'border-primary/30 bg-primary/5 text-primary hover:bg-primary/10' : 'lg-inset text-text-muted'}`"
                  @click="resetConfirmState = { connection: conn, resetCreditCount: getCodexResetCreditCount(quotaData[conn.id]) }"
                >
                  <span class="material-symbols-outlined text-[15px]">restart_alt</span>
                  <span>{{ getCodexResetCreditCount(quotaData[conn.id]) }}</span>
                </button>
                <button
                  type="button"
                  :aria-label="conn.provider === 'codex' ? 'View Codex reset credit expiry' : 'View Claude Code reset expiry'"
                  :title="conn.provider === 'codex' ? 'View Codex reset credit expiry' : 'View Claude Code reset expiry'"
                  class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-muted transition-colors hover:bg-black/5 hover:text-primary disabled:cursor-not-allowed disabled:opacity-50 dark:border-white/10 dark:hover:bg-white/5"
                  @click="conn.provider === 'codex' ? handleViewCodexResetCredits(conn) : handleViewClaudeResets(conn, quotaData[conn.id].raw.resetCredits)"
                >
                  <span class="material-symbols-outlined text-[17px]">schedule</span>
                </button>
              </template>

              <button
                v-if="AUTO_PING_SETTINGS_KEYS[conn.provider] && conn.authType === 'oauth'"
                type="button"
                aria-label="Configure auto-ping"
                :title="autoPingTooltip(conn)"
                :class="`flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:bg-black/5 dark:hover:bg-white/5 ${(autoPingConfigs[conn.provider]?.connections?.[conn.id] === true || autoPingConfigs[conn.provider]?.schedules?.[conn.id]?.enabled === true) ? 'text-primary' : 'text-text-muted'}`"
                @click="scheduleConnection = conn"
              >
                <span class="material-symbols-outlined text-[18px]">bolt</span>
              </button>

              <button
                type="button"
                title="Refresh quota"
                aria-label="Refresh quota"
                class="flex h-8 w-8 items-center justify-center rounded-lg transition-colors hover:bg-black/5 disabled:opacity-50 dark:hover:bg-white/5"
                :disabled="quotaLoading[conn.id]"
                @click="refreshProvider(conn.id, conn.provider)"
              >
                <span class="material-symbols-outlined text-[18px] text-text-muted" :class="quotaLoading[conn.id] ? 'animate-spin' : ''">refresh</span>
              </button>
              <!-- ponytail: edit membuka modal placeholder lokal & delete no-op tanpa fetch; toggle connection kini PUT /api/connections/{id} nyata (handleToggleConnection). -->
              <button
                type="button"
                title="Edit connection"
                aria-label="Edit connection"
                class="flex h-8 w-8 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary disabled:opacity-50 dark:hover:bg-white/5"
                @click="selectedConnection = conn; showEditModal = true"
              >
                <span class="material-symbols-outlined text-[18px]">edit</span>
              </button>
              <button
                type="button"
                title="Delete connection"
                aria-label="Delete connection"
                class="flex h-8 w-8 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10 disabled:opacity-50"
                :disabled="deletingId === conn.id"
                @click="handleDeleteConnection(conn)"
              >
                <span class="material-symbols-outlined text-[18px]">delete</span>
              </button>
              <div class="inline-flex items-center pl-0.5" :title="(conn.isActive ?? true) ? 'Disable connection' : 'Enable connection'">
                <Toggle size="sm" :checked="conn.isActive ?? true" @change="(v) => handleToggleConnection(conn, v)" />
              </div>
            </div>
          </div>
        </div>

        <div class="px-2 py-1.5">
          <QuotaTable
            v-if="!quotaData[conn.id]?.message || (quotaData[conn.id]?.quotas?.length || 0) > 0"
            :quotas="filterQuotasByVisibility(conn.provider, quotaData[conn.id]?.quotas || [], quotaVisibility)"
            compact
            sort-mode="default"
            :show-sort-label="conn.provider === 'codex' && quotaSortMode !== 'default'"
            :on-hide-quota="(quotaRow) => handleHideQuota(conn.provider, quotaRow)"
          />
          <p v-if="quotaErrors[conn.id]" class="px-2 py-1 text-[11px] text-red-500">{{ quotaErrors[conn.id] }}</p>
          <div
            v-if="USAGE_CREDENTIALS[conn.provider] && (quotaData[conn.id]?.quotas?.length || 0) === 0"
            class="flex flex-col items-center justify-center gap-2 py-5 text-center"
          >
            <span class="material-symbols-outlined text-[26px] text-text-muted">key</span>
            <p class="max-w-[280px] text-xs leading-relaxed text-text-muted">{{ USAGE_CREDENTIALS[conn.provider].prompt }}</p>
            <Button size="sm" variant="secondary" icon="add" @click="usageCredentialConnection = conn">
              Add {{ USAGE_CREDENTIALS[conn.provider].title }}
            </Button>
          </div>
          <p
            v-if="quotaData[conn.id]?.message"
            :class="(quotaData[conn.id]?.quotas?.length || 0) > 0 ? 'mt-2 px-1 text-[10px] leading-relaxed text-text-muted' : USAGE_CREDENTIALS[conn.provider] ? 'px-2 pb-4 text-center text-[10px] leading-relaxed text-text-muted' : 'py-5 text-center text-xs text-text-muted'"
          >
            {{ quotaData[conn.id].message }}
          </p>
          <div
            v-if="getHiddenQuotaRows(conn.provider, quotaData[conn.id]?.quotas || [], quotaVisibility).length > 0"
            class="mt-2 flex min-w-0 items-center gap-1 border-t border-black/5 pt-2 text-[10px] text-text-muted dark:border-white/5"
          >
            <span class="material-symbols-outlined shrink-0 text-[14px]">visibility_off</span>
            <span class="shrink-0">Hidden:</span>
            <div class="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto whitespace-nowrap pb-2">
              <button
                v-for="quotaRow in getHiddenQuotaRows(conn.provider, quotaData[conn.id]?.quotas || [], quotaVisibility)"
                :key="getQuotaVisibilityKey(quotaRow)"
                type="button"
                class="shrink-0 rounded-md border border-black/10 px-1.5 py-0.5 transition-colors hover:bg-black/5 hover:text-text-primary dark:border-white/10 dark:hover:bg-white/5"
                title="Show this quota row"
                @click="handleShowQuota(conn.provider, quotaRow)"
              >
                {{ quotaRow.name }}
              </button>
            </div>
          </div>
        </div>
      </Card>
    </div>

    <!-- ponytail: shared Pagination belum terport — footer paginasi lokal setara asal (dirender hanya bila lebih dari 1 halaman). -->
    <div v-if="pagination.totalPages > 1" class="rounded-xl border border-border bg-surface-2 px-3 py-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs text-text-muted">{{ connectionsPageSummary }}</span>
        <div class="flex flex-wrap items-center gap-2">
          <select
            :value="isCustomPageSize ? 'custom' : String(pageSize)"
            class="h-9 rounded-full px-3 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
            aria-label="Accounts per page"
            @change="($event) => { const v = $event.target.value; if (v !== 'custom') applyPageSize(Number.parseInt(v, 10)); }"
          >
            <option v-for="option in ACCOUNT_PAGE_SIZE_OPTIONS" :key="option" :value="String(option)">{{ option }} / page</option>
            <option value="custom">Custom</option>
          </select>
          <input
            v-model="customPageSizeInput"
            type="number"
            min="1"
            :max="String(ACCOUNT_PAGE_SIZE_MAX)"
            inputmode="numeric"
            class="h-8 w-20 rounded-[12px] px-2 text-xs text-text-primary lg-inset outline-none transition-colors hover:bg-black/5 dark:hover:bg-white/10"
            aria-label="Custom accounts per page"
            placeholder="Custom"
            @blur="onCustomPageSizeCommit"
            @keydown="($event) => { if ($event.key === 'Enter') onCustomPageSizeCommit(); }"
          />
          <span class="text-xs text-text-muted">Page {{ pagination.page }} / {{ pagination.totalPages }}</span>
        </div>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            class="flex h-8 items-center rounded-lg border border-black/10 px-3 text-xs text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
            :disabled="pagination.page <= 1"
            @click="page = 1"
          >First Page</button>
          <button
            type="button"
            class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
            aria-label="Previous accounts page"
            :disabled="pagination.page <= 1"
            @click="page = Math.max(1, page - 1)"
          >
            <span class="material-symbols-outlined text-[16px]">chevron_left</span>
          </button>
          <button
            type="button"
            class="flex h-8 w-8 items-center justify-center rounded-lg border border-black/10 text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
            aria-label="Next accounts page"
            :disabled="pagination.page >= pagination.totalPages"
            @click="page = Math.min(pagination.totalPages, page + 1)"
          >
            <span class="material-symbols-outlined text-[16px]">chevron_right</span>
          </button>
          <button
            type="button"
            class="flex h-8 items-center rounded-lg border border-black/10 px-3 text-xs text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:border-white/10 dark:hover:bg-white/5"
            :disabled="pagination.page >= pagination.totalPages"
            @click="page = pagination.totalPages"
          >Last Page</button>
        </div>
      </div>
    </div>

    <ConfirmModal
      :is-open="Boolean(resetConfirmState)"
      :title="resetConfirmState?.connection?.provider === 'claude' ? 'Reset Claude limits?' : 'Reset Codex limit?'"
      :message="resetConfirmState?.connection?.provider === 'claude' ? `Refills your ${formatClaudeResetClears(quotaData[resetConfirmState.connection.id]?.raw?.resetCredits?.clears)} now for ${getConnectionLabel(resetConfirmState.connection) || 'this account'} · your weekly reset day stays ${formatCreditDate(quotaData[resetConfirmState.connection.id]?.raw?.resetCredits?.weeklyResetsAt)}. This cannot be undone. Resets left: ${resetConfirmState.resetCreditCount ?? 0}.` : `Use 1 Codex reset credit for ${getConnectionLabel(resetConfirmState?.connection || {}) || 'this account'}. This cannot be undone. Remaining credits: ${resetConfirmState?.resetCreditCount ?? 0}.`"
      confirm-text="Reset limit"
      cancel-text="Cancel"
      variant="danger"
      :loading="Boolean(resettingLimitId)"
      @close="resetConfirmState = null"
      @confirm="onResetConfirm"
    />

    <div v-if="resetCreditsState" class="fixed inset-0 z-50 flex items-center justify-center px-4">
      <div class="absolute inset-0 lg-scrim" aria-hidden="true" @click="resetCreditsState = null" />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Reset credit expiry"
        tabindex="-1"
        class="relative w-full max-w-2xl overflow-hidden rounded-[28px] border border-border lg-glass-strong lg-materialize"
      >
        <div class="flex items-start justify-between gap-3 border-b border-border px-4 py-3">
          <div class="min-w-0">
            <h3 class="text-base font-semibold text-text-primary">
              {{ resetCreditsState.data?.kind === "claude" ? "Claude Code Limit Resets" : "Codex Reset Credit Expiry" }}
            </h3>
            <p class="mt-0.5 truncate text-xs text-text-muted">
              {{ getConnectionLabel(resetCreditsState.connection) || (resetCreditsState.data?.kind === "claude" ? "Claude account" : "Codex account") }}
            </p>
          </div>
          <button
            type="button"
            class="flex h-8 w-8 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-text-primary dark:hover:bg-white/5"
            aria-label="Close reset credit expiry modal"
            @click="resetCreditsState = null"
          >
            <span class="material-symbols-outlined text-[18px]">close</span>
          </button>
        </div>

        <div class="max-h-[70vh] overflow-auto p-4">
          <div v-if="resetCreditsState.loading" class="flex items-center justify-center gap-2 py-10 text-sm text-text-muted">
            <span class="material-symbols-outlined animate-spin text-[20px]">progress_activity</span>
            Loading reset credits...
          </div>
          <div v-else-if="resetCreditsState.error" class="rounded-xl border border-red-500/20 bg-red-500/10 px-3 py-2 text-sm text-red-600 dark:text-red-300">
            {{ resetCreditsState.error }}
          </div>
          <div v-else-if="resetCreditsState.data?.kind === 'claude' && resetCreditsState.data.grants?.length" class="space-y-3">
            <div class="flex items-center justify-between rounded-xl border border-border bg-surface-2 px-3 py-2 text-xs text-text-muted">
              <span>{{ resetCreditsState.data.availableCount ?? 0 }} reset{{ resetCreditsState.data.availableCount === 1 ? "" : "s" }} left</span>
              <span>Weekly reset day: {{ formatCreditDate(resetCreditsState.data.weeklyResetsAt) }}</span>
            </div>
            <div class="overflow-x-auto rounded-xl border border-black/10 dark:border-white/10">
              <table class="w-full min-w-[560px] text-left text-sm">
                <thead class="bg-black/[0.03] text-xs uppercase tracking-wide text-text-muted dark:bg-white/[0.04]">
                  <tr>
                    <th class="px-3 py-2 font-medium">Reset</th>
                    <th class="px-3 py-2 font-medium">Left</th>
                    <th class="px-3 py-2 font-medium">Refills</th>
                    <th class="px-3 py-2 font-medium">Use By</th>
                    <th class="px-3 py-2 font-medium">Remaining</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="grant in resetCreditsState.data.grants || []" :key="grant.id" class="border-t border-black/5 dark:border-white/5">
                    <td class="px-3 py-2">
                      <div class="text-text-primary">{{ grant.label || grant.id }}</div>
                      <span class="mt-1 inline-block rounded-full bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary">{{ claudeGrantStatus(grant) }}</span>
                    </td>
                    <td class="whitespace-nowrap px-3 py-2 font-medium tabular-nums text-text-primary">{{ grant.resetsLeft }} / {{ grant.resetsTotal }}</td>
                    <td class="px-3 py-2 text-text-muted">{{ formatClaudeResetClears(grant.clears) }}</td>
                    <td class="px-3 py-2 text-text-primary">{{ formatCreditDate(grant.endsAt) }}</td>
                    <td class="whitespace-nowrap px-3 py-2 font-medium text-text-primary">{{ formatTimeRemaining(grant.endsAt) }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>
          <div v-else-if="resetCreditsState.data?.credits?.length" class="space-y-3">
            <div class="flex items-center justify-between rounded-xl border border-border bg-surface-2 px-3 py-2 text-xs text-text-muted">
              <span>{{ resetCreditsState.data.credits.length }} reset credit{{ resetCreditsState.data.credits.length === 1 ? "" : "s" }}</span>
              <span>{{ resetCreditsState.data.availableCount ?? 0 }} available</span>
            </div>
            <div class="overflow-x-auto rounded-xl border border-black/10 dark:border-white/10">
              <table class="w-full min-w-[560px] text-left text-sm">
                <thead class="bg-black/[0.03] text-xs uppercase tracking-wide text-text-muted dark:bg-white/[0.04]">
                  <tr>
                    <th class="px-3 py-2 font-medium">Status</th>
                    <th class="px-3 py-2 font-medium">Granted At</th>
                    <th class="px-3 py-2 font-medium">Expires At</th>
                    <th class="px-3 py-2 font-medium">Remaining</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="(credit, index) in resetCreditsState.data.credits" :key="`${credit.status}-${credit.expiresAt || index}`" class="border-t border-black/5 dark:border-white/5">
                    <td class="px-3 py-2">
                      <span class="rounded-full bg-primary/10 px-2 py-0.5 text-xs font-medium text-primary">{{ credit.status || "unknown" }}</span>
                    </td>
                    <td class="px-3 py-2 text-text-muted">{{ formatCreditDate(credit.grantedAt) }}</td>
                    <td class="px-3 py-2 text-text-primary">{{ formatCreditDate(credit.expiresAt) }}</td>
                    <td class="whitespace-nowrap px-3 py-2 font-medium text-text-primary">{{ formatTimeRemaining(credit.expiresAt) }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>
          <div v-else class="rounded-xl border border-border bg-surface-2 px-3 py-8 text-center text-sm text-text-muted">
            {{ resetCreditsState.data?.kind === "claude" ? "No limit resets available for this account." : "No reset credit details returned for this account." }}
          </div>
        </div>
      </div>
    </div>

    <UsageCredentialModal
      v-if="usageCredentialConnection"
      :is-open="Boolean(usageCredentialConnection)"
      :connection="usageCredentialConnection"
      :credential="USAGE_CREDENTIALS[usageCredentialConnection.provider]"
      @close="usageCredentialConnection = null"
      @saved="onUsageCredentialSaved"
    />

    <EditConnectionModal
      :is-open="showEditModal"
      :connection="selectedConnection"
      :on-save="onEditSave"
      :on-close="() => { showEditModal = false; selectedConnection = null; }"
      @close="showEditModal = false; selectedConnection = null"
    />

    <AutoPingScheduleModal
      v-if="scheduleConnection"
      :is-open="Boolean(scheduleConnection)"
      :connection="scheduleConnection"
      :reactive="autoPingConfigs[scheduleConnection.provider]?.connections?.[scheduleConnection.id] === true"
      :schedule="autoPingConfigs[scheduleConnection.provider]?.schedules?.[scheduleConnection.id] || null"
      :on-save="onScheduleSave"
      :on-close="() => { scheduleConnection = null; }"
    />
  </div>
</template>
