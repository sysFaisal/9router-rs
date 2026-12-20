<!-- ponytail: port visual 1:1 dari 9router providers/[id]/page.js. Katalog provider kini dari GET /api/providers/catalog (registry backend), custom node dari GET /api/provider-nodes, connections dari GET /api/connections; models/disabled kini nyata GET+POST+DELETE dengan rollback snapshot; toggle aktif kini PUT /api/connections/{id} dengan rollback (pola provider_detail.rs Leptos). Save/delete/test/import/aliases/custom kini nyata (POST /api/providers, DELETE /api/providers/{id}, POST /api/providers/{id}/test, GET+POST+DELETE /api/models/alias|custom, import via GET /api/providers/{id}/models + POST /api/models/custom); delete node DELETE /api/provider-nodes/{id}; thinking-mode PATCH /api/settings {providerThinking}; round-robin PATCH {providerStrategies}; auto-ping PATCH {claudeAutoPing|codexAutoPing} dengan rollback snapshot. Shared OAuthModal/KiroOAuthWrapper/CursorAuthModal/ZedAuthModal/XiaomiMimoAuthModal/IFlowCookieModal/GitLabAuthModal/EditConnectionModal/NoAuthProxyCard dipakai langsung (aliran OAuth di dalamnya non-operasional di slice statis); Select thinking-mode lokal dipertahankan karena styling pill khusus berbeda dari Select shared; file shared tidak diubah. -->
<script setup>
import { computed, ref, watch } from "vue";
import { RouterLink, useRoute, useRouter } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import Input from "@/shared/components/Input.vue";
import Loading from "@/shared/components/Loading.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Toggle from "@/shared/components/Toggle.vue";
import OAuthModal from "@/shared/components/OAuthModal.vue";
import KiroOAuthWrapper from "@/shared/components/KiroOAuthWrapper.vue";
import CursorAuthModal from "@/shared/components/CursorAuthModal.vue";
import ZedAuthModal from "@/shared/components/ZedAuthModal.vue";
import GitLabAuthModal from "@/shared/components/GitLabAuthModal.vue";
import XiaomiMimoAuthModal from "@/shared/components/XiaomiMimoAuthModal.vue";
import IFlowCookieModal from "@/shared/components/IFlowCookieModal.vue";
import EditConnectionModal from "@/shared/components/EditConnectionModal.vue";
import NoAuthProxyCard from "@/shared/components/NoAuthProxyCard.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import AddApiKeyModal from "./AddApiKeyModal.vue";
import AddCustomModelModal from "./AddCustomModelModal.vue";
import AutoPingScheduleModal from "./AutoPingScheduleModal.vue";
import BulkImportCodexModal from "./BulkImportCodexModal.vue";
import BulkImportGrokCliModal from "./BulkImportGrokCliModal.vue";
import CompatibleModelsSection from "./CompatibleModelsSection.vue";
import ConnectionRow from "./ConnectionRow.vue";
import CustomConfigCard from "./CustomConfigCard.vue";
import EditCompatibleNodeModal from "./EditCompatibleNodeModal.vue";
import ModelRow from "./ModelRow.vue";
import MinimaxLeaseButton from "../components/MinimaxLeaseButton.vue";
import WebLoginButton from "../components/WebLoginButton.vue";


const RECONNECT_UNSUPPORTED_PROVIDERS = new Set(["kiro", "cursor", "zed", "gitlab", "codex", "xai", "trae", "windsurf", "xiaomi-mimo"]);
const MCODE_LEASE_PROVIDERS = new Set(["minimax-code", "minimax-code-global"]);
const WEB_LOGIN_PROVIDERS = new Set(["grok-web", "chatgpt-web", "gemini-web", "muse-web", "deepseek-web", "uc-web"]);
const LIVE_MODEL_CATALOG_PROVIDERS = new Set(["cursor", "zed", "claude", "commandcode", "antigravity"]);
const AUTO_PING_SETTINGS_KEYS = { claude: "claudeAutoPing", codex: "codexAutoPing" };

const route = useRoute();
const router = useRouter();
const { copied, copy } = useCopyToClipboard();

const providerId = computed(() => route.params.id || "");
const isOpenAICompatible = computed(() => providerId.value.startsWith("openai-compatible-"));
const isAnthropicCompatible = computed(() => providerId.value.startsWith("anthropic-compatible-"));
const isCompatible = computed(() => isOpenAICompatible.value || isAnthropicCompatible.value);

const providerNodes = ref([]);
const providerNodesLoading = ref(false);
const providerNodesError = ref("");
const providerNode = computed(() => providerNodes.value.find((n) => n && n.id === providerId.value) || null);
// Katalog provider nyata dari backend (registry yang sama dengan asal); bukan preview lokal.
const catalogProviders = ref([]);
const catalogLoading = ref(false);
const catalogError = ref("");
const providerEntry = computed(() => catalogProviders.value.find((p) => p && p.id === providerId.value) || null);
const providerNotFound = computed(() => {
  if (isCompatible.value) return !providerNode.value;
  return !providerEntry.value;
});
const detailLoading = computed(() => providerNodesLoading.value || catalogLoading.value);
async function fetchProviderNodesDetail() {
  if (!isCompatible.value) return;
  providerNodesLoading.value = true;
  providerNodesError.value = "";
  try {
    const res = await fetch("/api/provider-nodes", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    const items = data && Array.isArray(data.nodes) ? data.nodes : null;
    if (!items) throw new Error("Invalid provider nodes response");
    providerNodes.value = items
      .filter((n) => n && String(n.id || "").trim())
      .map((n) => ({ id: String(n.id), name: String(n.name || n.id), type: n.type, apiType: n.apiType, prefix: n.prefix, baseUrl: n.baseUrl }));
  } catch (error) {
    providerNodes.value = [];
    providerNodesError.value = error?.message || "Failed to load provider";
  } finally {
    providerNodesLoading.value = false;
  }
}
async function fetchProviderCatalogDetail() {
  if (isCompatible.value) return;
  catalogLoading.value = true;
  catalogError.value = "";
  try {
    const res = await fetch("/api/providers/catalog", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    const items = data && Array.isArray(data.providers) ? data.providers : null;
    if (!items) throw new Error("Invalid provider catalog response");
    catalogProviders.value = items.filter((p) => p && String(p.id || "").trim());
  } catch (error) {
    catalogProviders.value = [];
    catalogError.value = error?.message || "Failed to load provider";
  } finally {
    catalogLoading.value = false;
  }
}

const providerInfo = computed(() => {
  const node = providerNode.value;
  if (node) {
    return {
      id: node.id,
      name: node.name || (node.type === "anthropic-compatible" ? "Anthropic Compatible" : "OpenAI Compatible"),
      color: node.type === "anthropic-compatible" ? "#D97757" : "#10A37F",
      textIcon: node.type === "anthropic-compatible" ? "AC" : "OC",
      apiType: node.apiType,
      baseUrl: node.baseUrl,
      type: node.type,
    };
  }
  const p = providerEntry.value;
  if (!p) return null;
  return { id: p.id, name: p.name, color: p.color, textIcon: (p.name || p.id).slice(0, 2).toUpperCase(), authModes: p.authModes || [], noAuth: !!p.noAuth, category: p.category, deprecationNotice: p.deprecationNotice };
});

const authModes = computed(() => providerInfo.value?.authModes || []);
const isOAuth = computed(() => {
  const p = providerEntry.value;
  return !!p && (p.category === "oauth" || p.category === "free" || authModes.value.includes("oauth") || (p.directAuthModes || []).includes("oauth"));
});
const supportsApiKeyAuth = computed(() => {
  const p = providerEntry.value;
  return !!p && (p.category === "apikey" || p.category === "freeTier" || authModes.value.includes("apikey") || (p.directAuthModes || []).includes("apikey"));
});
const supportsReconnect = computed(() => isOAuth.value && !RECONNECT_UNSUPPORTED_PROVIDERS.has(providerId.value));
const isFreeNoAuth = computed(() => !!providerInfo.value?.noAuth);
const hasDualAuthModes = computed(() => !isCompatible.value && isOAuth.value && supportsApiKeyAuth.value);

const oauthConnectionLabel = computed(() => {
  const id = providerId.value;
  if (id === "xai") return "Grok Build OAuth";
  if (id === "grok-cli") return "Grok CLI Device Login";
  if (id === "kimi") return "Kimi Coding OAuth";
  if (id === "opencode-go" || id === "opencode-zen") return "OpenCode Console Sign-in";
  if (id === "opendesign-go") return "OpenDesign Sign-in";
  return "OAuth";
});
const apiKeyConnectionLabel = computed(() => {
  const id = providerId.value;
  if (id === "xai") return "xAI API Key";
  if (id === "kimi") return "Kimi API Key";
  if (id === "qoder" || id === "qoder-cn") return "PAT";
  return "API Key";
});

const providerAlias = computed(() => providerEntry.value?.alias || providerId.value);
const providerStorageAlias = computed(() => (isCompatible.value ? providerId.value : providerAlias.value));
const providerDisplayAlias = computed(() => (isCompatible.value ? providerNode.value?.prefix || providerId.value : providerAlias.value));

const staticModels = computed(() => providerEntry.value?.models || []);
const models = computed(() => staticModels.value);
const modelAliases = ref({});
const customModels = ref([]);
const kiloFreeModels = ref([]);
const suggestedModels = ref([]);
const liveModelsError = ref(null);

const allModels = computed(() =>
  [...models.value, ...kiloFreeModels.value.filter((fm) => !models.value.some((m) => m.id === fm.id))].filter(
    (m) => !m.kinds || m.kinds.includes("llm"),
  ),
);
const disabledModelIds = ref([]);
const disabledSet = computed(() => new Set(disabledModelIds.value));
const displayModels = computed(() => allModels.value.filter((m) => !disabledSet.value.has(m.id)));
const disabledDisplayModels = computed(() => allModels.value.filter((m) => disabledSet.value.has(m.id)));

// ponytail: getProviderCustomModelRows asal dari shared util; derivasi lokal kecil setara.
const customModelRows = computed(() => {
  const rows = [];
  for (const m of customModels.value) {
    if (m.providerAlias !== providerStorageAlias.value) continue;
    if ((m.kind || m.type || "llm") !== "llm") continue;
    rows.push({ id: m.id, name: m.name, alias: undefined, source: "custom", fullModel: `${providerDisplayAlias.value}/${m.id}` });
  }
  for (const [alias, full] of Object.entries(modelAliases.value)) {
    if (!String(full).startsWith(`${providerStorageAlias.value}/`)) continue;
    const id = String(full).slice(providerStorageAlias.value.length + 1);
    if (rows.some((r) => r.id === id)) continue;
    rows.push({ id, alias, source: "alias", fullModel: `${providerDisplayAlias.value}/${id}` });
  }
  return rows;
});

// ponytail: getCaps/useModelCaps asal dari shared hook; preview lokal — vision/reasoning berdasarkan pola nama model asal sederhana.
const CAPACITY_META_LOCAL = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};
function capsForModel(modelId) {
  const declared = customModels.value.find(
    (m) => m.providerAlias === providerStorageAlias.value && m.id === modelId && (m.kind || m.type || "llm") === "llm",
  )?.caps;
  const id = String(modelId || "").toLowerCase();
  const vision = /(vision|gpt-4o|gpt-5|gemini|claude|qwen.*vl|llava)/.test(id);
  const reasoning = /(reason|thinking|o1|o3|o4|r1|deepseek|claude|gpt-5|gemini-2\.5|kimi|glm|qwen3)/.test(id);
  return {
    vision: typeof declared?.vision === "boolean" ? declared.vision : vision,
    reasoning: typeof declared?.reasoning === "boolean" ? declared.reasoning : reasoning,
  };
}
// ponytail: thinkingLevels asal dari open-sse registry; preview lokal berdasarkan pola model umum (claude/gpt/gemini/deepseek/kimi).
function previewThinkingLevels(modelId) {
  const id = String(modelId || "").toLowerCase();
  if (/gpt-5|codex/.test(id)) return ["minimal", "low", "medium", "high", "xhigh"];
  if (/gemini-3/.test(id)) return ["minimal", "low", "medium", "high"];
  if (/gemini/.test(id)) return ["low", "medium", "high"];
  if (/deepseek/.test(id)) return ["high", "max"];
  if (/kimi/.test(id)) return ["low", "medium", "high", "max"];
  if (/claude/.test(id)) return ["low", "medium", "high", "max"];
  if (/glm|zai/.test(id)) return ["thinking"];
  return null;
}
const thinkingMode = ref("auto");
const providerThinkingLevels = computed(() => {
  const set = new Set();
  const seen = new Set();
  const add = (modelId) => {
    if (!modelId || seen.has(modelId)) return;
    seen.add(modelId);
    const lv = previewThinkingLevels(modelId);
    if (lv) lv.forEach((l) => set.add(l));
  };
  allModels.value.forEach((m) => add(m.id));
  customModels.value.forEach((m) => { if (m.providerAlias === providerStorageAlias.value) add(m.id); });
  return set.size ? ["auto", ...[...set]] : null;
});
function resolveThinkingSuffix(modelId) {
  if (!thinkingMode.value || thinkingMode.value === "auto") return null;
  const levels = previewThinkingLevels(modelId);
  return levels && levels.includes(thinkingMode.value) ? thinkingMode.value : null;
}

const proxyPools = ref([]);
async function fetchDetailProxyPools() {
  try {
    const res = await fetch("/api/proxy-pools", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok || !data || !Array.isArray(data.proxyPools)) return;
    proxyPools.value = data.proxyPools;
  } catch {
    proxyPools.value = [];
  }
}
const connections = ref([]);
const connFetchSeq = ref(0);
const disabledFetchSeq = ref(0);
function isEmptyVal(v) {
  return v === null || v === undefined || (typeof v === "string" && !v.trim()) || (Array.isArray(v) && v.length === 0) || (typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0);
}
function connFromApiDetail(v, idx) {
  const id = String(v.id || "").trim();
  if (!id) return null;
  let name = String(v.name || "").trim();
  if (!name) name = String(v.email || "").trim();
  const ts = String(v.testStatus || "").toLowerCase();
  const status = !isEmptyVal(v.lastError) || !isEmptyVal(v.errorCode) || ["error", "expired", "unavailable"].includes(ts) ? "error" : "active";
  return {
    ...v,
    id,
    name,
    authType: String(v.authType || "").trim().toLowerCase(),
    isActive: v.isActive === undefined || v.isActive === null ? true : v.isActive,
    testStatus: status,
    priority: typeof v.priority === "number" ? v.priority : idx + 1,
    providerSpecificData: v.providerSpecificData && typeof v.providerSpecificData === "object" ? v.providerSpecificData : {},
  };
}
async function fetchDetailConnections() {
  const seq = ++connFetchSeq.value;
  const id = providerId.value;
  if (!id || isFreeNoAuth.value) return;
  try {
    const filter = JSON.stringify({ provider: id });
    const res = await fetch(`/api/connections?filter=${encodeURIComponent(filter)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!Array.isArray(data) || seq !== connFetchSeq.value) return;
    connections.value = data.map(connFromApiDetail).filter(Boolean);
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal (pola Leptos).
  }
}
async function fetchDisabledModels() {
  const seq = ++disabledFetchSeq.value;
  const alias = providerStorageAlias.value;
  if (isCompatible.value || !alias) return;
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(alias)}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!data || !Array.isArray(data.ids) || seq !== disabledFetchSeq.value) return;
    disabledModelIds.value = data.ids.filter((x) => typeof x === "string");
  } catch {
    // ponytail: gagal fetch pertahankan state lokal.
  }
}
const showOAuthModal = ref(false);
const reconnectConnectionId = ref(null);
const showXiaomiMimoModal = ref(false);
const showIFlowCookieModal = ref(false);
const showAddApiKeyModal = ref(false);
const addConnectionError = ref("");
const showBulkImportCodex = ref(false);
const showBulkImportGrokCli = ref(false);
const showEditModal = ref(false);
const showEditNodeModal = ref(false);
const showBulkProxyModal = ref(false);
const selectedConnection = ref(null);
const modelTestResults = ref({});
const modelsTestError = ref("");
const testingModelIds = ref(new Set());
const showAddCustomModel = ref(false);
const selectedConnectionIds = ref([]);
const bulkProxyPoolId = ref("__none__");
const bulkUpdatingProxy = ref(false);
const providerStrategy = ref(null);
const providerStickyLimit = ref("1");
const autoPing = ref({ enabled: false, connections: {}, schedules: {} });
const scheduleConnection = ref(null);
const confirmState = ref(null);
const showAgRiskModal = ref(false);
const oneByOneRunning = ref(false);
const oneByOneStopping = ref(false);
const oneByOneCurrentConnectionId = ref(null);
const oneByOneResults = ref({});
const oneByOneSummary = ref(null);
const importingQoderModels = ref(false);
const importingClineModels = ref(false);
const headerImgError = ref(false);

// ponytail: watch immediate wajib sesudah semua ref di atas terinisialisasi;
// bila di atas, callback membaca ref yang belum dideklarasikan (TDZ) dan fetch tidak jalan.
watch(
  providerId,
  (id) => {
    connections.value = [];
    selectedConnectionIds.value = [];
    disabledModelIds.value = [];
    modelTestResults.value = {};
    oneByOneResults.value = {};
    oneByOneSummary.value = null;
    fetchProviderNodesDetail();
    fetchProviderCatalogDetail();
    fetchDetailProxyPools();
    fetchDetailConnections();
    fetchDisabledModels();
    fetchAliasesPage();
    fetchCustomModelsPage();
    fetchDetailSettings();
  },
  { immediate: true },
);

const selectedConnections = computed(() => connections.value.filter((c) => selectedConnectionIds.value.includes(c.id)));
const allSelected = computed(() => connections.value.length > 0 && selectedConnectionIds.value.length === connections.value.length);
const activePools = computed(() => proxyPools.value.filter((p) => p.isActive === true));
const selectedProxySummary = computed(() => {
  if (selectedConnections.value.length === 0) return "";
  const poolIds = new Set(selectedConnections.value.map((c) => c.providerSpecificData?.proxyPoolId || "__none__"));
  if (poolIds.size === 1) {
    const onlyId = [...poolIds][0];
    if (onlyId === "__none__") return "All selected currently unbound";
    const pool = proxyPools.value.find((p) => p.id === onlyId);
    return `All selected currently bound to ${pool?.name || onlyId}`;
  }
  return "Selected connections have mixed proxy bindings";
});
const headerIconPath = computed(() => {
  const info = providerInfo.value;
  if (!info) return "";
  if (isOpenAICompatible.value && info.apiType) return info.apiType === "responses" ? "/providers/oai-r.png" : "/providers/oai-cc.png";
  if (isAnthropicCompatible.value) return "/providers/anthropic-m.png";
  return `/providers/${info.id}.png`;
});
const isLiveCatalog = computed(() => LIVE_MODEL_CATALOG_PROVIDERS.has(providerId.value));

function getScheduleSlotLabelsLocal(schedule) {
  if (!schedule?.enabled) return [];
  const parts = String(schedule.anchor || "09:30").split(":").map(Number);
  const hour = parts[0] || 9;
  const minute = parts[1] || 30;
  const windowHours = Number(schedule.windowHours) || 5;
  const slotsPerDay = Number(schedule.slotsPerDay) || 3;
  const labels = [];
  let total = hour * 60 + minute;
  for (let i = 0; i < slotsPerDay; i++) {
    labels.push(`${String(Math.floor(total / 60) % 24).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`);
    total += Math.round(windowHours * 60);
  }
  return labels;
}
function autoPingFor(conn) {
  if (!AUTO_PING_SETTINGS_KEYS[providerId.value] || conn.authType !== "oauth") return null;
  const reactiveOn = autoPing.value.connections[conn.id] === true;
  const scheduleOn = autoPing.value.schedules?.[conn.id]?.enabled === true;
  return {
    isActive: reactiveOn || scheduleOn,
    reactiveOn,
    provider: providerId.value,
    scheduleOn,
    scheduleSummary: getScheduleSlotLabelsLocal(autoPing.value.schedules?.[conn.id]).join(" / "),
    onConfigure: () => { scheduleConnection.value = conn; },
  };
}

function triggerOAuthConnection() {
  if (providerId.value === "antigravity") { showAgRiskModal.value = true; return; }
  if (providerId.value === "xiaomi-mimo") { showXiaomiMimoModal.value = true; return; }
  if (isOAuth.value) { showOAuthModal.value = true; return; }
  addConnectionError.value = "";
  showAddApiKeyModal.value = true;
}
function triggerApiKeyConnection() { addConnectionError.value = ""; showAddApiKeyModal.value = true; }
// ponytail: handleSaveApiKey asal — POST /api/providers {provider, ...formData}; sukses refetch + tutup, gagal tampilkan error server.
async function handleSaveApiKey(data) {
  addConnectionError.value = "";
  try {
    const res = await fetch("/api/providers", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ provider: providerId.value, ...data }),
    });
    const body = await res.json().catch(() => null);
    if (res.ok) {
      await fetchDetailConnections();
      showAddApiKeyModal.value = false;
      return;
    }
    addConnectionError.value = body?.error || "Failed to save connection";
  } catch {
    addConnectionError.value = "Failed to save connection";
  }
}
function triggerAddConnection() {
  if (isOAuth.value) { triggerOAuthConnection(); return; }
  triggerApiKeyConnection();
}
function handleAgRiskConfirm() {
  showAgRiskModal.value = false;
  if (isOAuth.value) { showOAuthModal.value = true; return; }
  triggerApiKeyConnection();
}
function handleOAuthSuccess() { showOAuthModal.value = false; reconnectConnectionId.value = null; }
function closeOAuthModal() { showOAuthModal.value = false; reconnectConnectionId.value = null; }
function handleReconnect(conn) { showEditModal.value = false; reconnectConnectionId.value = conn.id; showOAuthModal.value = true; }

function handleSwapPriority(index1, index2) {
  if (index2 < 0 || index2 >= connections.value.length) return;
  const next = [...connections.value];
  [next[index1], next[index2]] = [next[index2], next[index1]];
  connections.value = next.map((c, idx) => ({ ...c, priority: idx + 1 }));
}
async function handleUpdateConnectionStatus(id, isActive) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) => (c.id === id ? { ...c, isActive } : c));
  try {
    const res = await fetch(`/api/connections/${encodeURIComponent(id)}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ isActive }),
    });
    if (!res.ok) throw new Error("update failed");
  } catch {
    connections.value = snapshot;
  }
}
async function handleUpdateProxy(connId, proxyPoolId) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) =>
    c.id === connId ? { ...c, providerSpecificData: { ...c.providerSpecificData, proxyPoolId: proxyPoolId || null } } : c,
  );
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(connId)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ proxyPoolId: proxyPoolId || null }) });
    if (!res.ok) connections.value = snapshot;
  } catch { connections.value = snapshot; }
}
function openEdit(conn) { selectedConnection.value = conn; showEditModal.value = true; }
function handleDelete(id) {
  confirmState.value = {
    title: "Delete Connection",
    message: "Delete this connection?",
    onConfirm: async () => {
      confirmState.value = null;
      try {
        const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "DELETE", credentials: "same-origin" });
        if (res.ok) connections.value = connections.value.filter((c) => c.id !== id);
      } catch { /* ponytail: gagal diam seperti asal */ }
    },
  };
}
function handleBulkDelete() {
  const count = selectedConnectionIds.value.length;
  if (count === 0) return;
  const ids = [...selectedConnectionIds.value];
  confirmState.value = {
    title: `Delete ${count} Connection${count > 1 ? "s" : ""}`,
    message: `Delete ${count} connection${count > 1 ? "s" : ""}? This cannot be undone.`,
    onConfirm: () => {
      confirmState.value = null;
      connections.value = connections.value.filter((c) => !ids.includes(c.id));
      selectedConnectionIds.value = [];
    },
  };
}
function toggleSelectConnection(id) {
  selectedConnectionIds.value = selectedConnectionIds.value.includes(id)
    ? selectedConnectionIds.value.filter((x) => x !== id)
    : [...selectedConnectionIds.value, id];
}
function toggleSelectAllConnections() {
  selectedConnectionIds.value = allSelected.value ? [] : connections.value.map((c) => c.id);
}
function clearSelection() { selectedConnectionIds.value = []; bulkProxyPoolId.value = "__none__"; }
function openBulkProxyModal() {
  if (selectedConnections.value.length === 0) return;
  const unique = [...new Set(selectedConnections.value.map((c) => c.providerSpecificData?.proxyPoolId || "__none__"))];
  bulkProxyPoolId.value = unique.length === 1 ? unique[0] : "__none__";
  showBulkProxyModal.value = true;
}
function closeBulkProxyModal() { if (!bulkUpdatingProxy.value) showBulkProxyModal.value = false; }
// ponytail: apply-proxy asal memperbarui connection via API -> hanya state lokal baris ini.
function applyProxyAssignments(assignments) {
  for (const { connectionId, proxyPoolId } of assignments) handleUpdateProxy(connectionId, proxyPoolId);
  showBulkProxyModal.value = false;
}
function handleApplySinglePool(proxyPoolId) {
  applyProxyAssignments(connections.value.map((c) => ({ connectionId: c.id, proxyPoolId })));
}
function handleApplyOneToOne() {
  if (activePools.value.length === 0) return;
  applyProxyAssignments(connections.value.map((c, i) => ({ connectionId: c.id, proxyPoolId: activePools.value[i % activePools.value.length].id })));
}
async function saveProviderStrategy(strategy, stickyLimit, prevStrategy, prevStickyLimit) {
  try {
    const settingsRes = await fetch("/api/settings", { cache: "no-store", credentials: "same-origin" });
    const settingsData = settingsRes.ok ? await settingsRes.json().catch(() => ({})) : {};
    const current = settingsData.providerStrategies || {};
    const override = {};
    if (strategy) override.fallbackStrategy = strategy;
    if (strategy === "round-robin" && stickyLimit !== "") override.stickyRoundRobinLimit = Number(stickyLimit) || 3;
    const updated = { ...current };
    if (Object.keys(override).length === 0) delete updated[providerId.value];
    else updated[providerId.value] = override;
    const res = await fetch("/api/settings", { method: "PATCH", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerStrategies: updated }) });
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      throw new Error(data?.error || `HTTP ${res.status}`);
    }
  } catch (e) {
    modelsTestError.value = e?.message || "Error saving provider strategy";
    if (prevStrategy !== undefined) providerStrategy.value = prevStrategy;
    if (prevStickyLimit !== undefined) providerStickyLimit.value = prevStickyLimit;
  }
}
function onRoundRobinToggle(enabled) {
  const prevStrategy = providerStrategy.value;
  const prevStickyLimit = providerStickyLimit.value;
  const strategy = enabled ? "round-robin" : null;
  const sticky = enabled ? (providerStickyLimit.value || "1") : providerStickyLimit.value;
  if (enabled && !providerStickyLimit.value) providerStickyLimit.value = "1";
  providerStrategy.value = strategy;
  void saveProviderStrategy(strategy, sticky, prevStrategy, prevStickyLimit);
}
function onStickyLimitChange(value) {
  const prevStickyLimit = providerStickyLimit.value;
  providerStickyLimit.value = value;
  void saveProviderStrategy("round-robin", value, providerStrategy.value, prevStickyLimit);
}
async function saveThinkingConfig(mode) {
  try {
    const settingsRes = await fetch("/api/settings", { cache: "no-store", credentials: "same-origin" });
    const settingsData = settingsRes.ok ? await settingsRes.json().catch(() => ({})) : {};
    const current = settingsData.providerThinking || {};
    const updated = { ...current };
    if (!mode || mode === "auto") delete updated[providerId.value];
    else updated[providerId.value] = { mode };
    const res = await fetch("/api/settings", { method: "PATCH", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerThinking: updated }) });
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      throw new Error(data?.error || `HTTP ${res.status}`);
    }
  } catch (e) {
    modelsTestError.value = e?.message || "Error saving thinking config";
  }
}
async function fetchDetailSettings() {
  try {
    const res = await fetch("/api/settings", { cache: "no-store", credentials: "same-origin" });
    if (!res.ok) return;
    const settingsData = await res.json().catch(() => ({}));
    const override = (settingsData.providerStrategies || {})[providerId.value] || {};
    providerStrategy.value = override.fallbackStrategy || null;
    providerStickyLimit.value = override.stickyRoundRobinLimit != null ? String(override.stickyRoundRobinLimit) : "1";
    const thinkingCfg = (settingsData.providerThinking || {})[providerId.value] || {};
    thinkingMode.value = thinkingCfg.mode || "auto";
    const autoPingSettingsKey = AUTO_PING_SETTINGS_KEYS[providerId.value];
    const apCfg = autoPingSettingsKey ? settingsData[autoPingSettingsKey] || {} : {};
    autoPing.value = { enabled: apCfg.enabled === true, connections: apCfg.connections || {}, schedules: apCfg.schedules || {} };
  } catch { /* ponytail: gagal fetch pertahankan state lokal */ }
}
const stopOneByOneRef = { current: false };
async function fetchAliasesPage() {
  try {
    const res = await fetch("/api/models/alias", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json().catch(() => ({}));
    modelAliases.value = data.aliases || {};
  } catch { /* ponytail: gagal fetch pertahankan state lokal */ }
}
async function fetchCustomModelsPage() {
  try {
    const res = await fetch("/api/models/custom", { cache: "no-store", credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json().catch(() => ({}));
    customModels.value = Array.isArray(data.models) ? data.models : [];
  } catch { /* ponytail: gagal fetch pertahankan state lokal */ }
}
async function handleDeleteAliasPage(alias) {
  try {
    const res = await fetch(`/api/models/alias?alias=${encodeURIComponent(alias)}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) await fetchAliasesPage();
  } catch { /* ponytail: gagal diam seperti asal */ }
}
async function handleAddCustomModelPage(modelId, type = "llm", providerAliasOverride = providerStorageAlias.value, caps, transport) {
  const res = await fetch("/api/models/custom", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerAlias: providerAliasOverride, id: modelId, type, ...(caps ? { caps } : {}), ...(transport ? { transport } : {}) }) });
  if (res.ok) { await fetchCustomModelsPage(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
  else { const data = await res.json().catch(() => ({})); throw new Error(data.error || "Failed to add custom model"); }
}
async function handleDeleteCustomModelPage(modelId, type = "llm", providerAliasOverride = providerStorageAlias.value) {
  try {
    const params = new URLSearchParams({ providerAlias: providerAliasOverride, id: modelId, type });
    const res = await fetch(`/api/models/custom?${params}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) { await fetchCustomModelsPage(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
  } catch { /* ponytail: gagal diam seperti asal */ }
}
async function handleSaveCustomFromModal(cleanId, type, caps, transport) {
  await handleAddCustomModelPage(cleanId, type, providerStorageAlias.value, caps, transport);
  showAddCustomModel.value = false;
}
async function handleUpdateConnectionPage(payload) {
  const id = selectedConnection.value?.id;
  if (!id) return;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    if (res.ok) { showEditModal.value = false; await fetchDetailConnections(); }
    else { const data = await res.json().catch(() => ({})); modelsTestError.value = data.error || "Failed to update connection"; }
  } catch { modelsTestError.value = "Failed to update connection"; }
}
async function handleUpdateNodePage(payload) {
  try {
    const res = await fetch(`/api/provider-nodes/${encodeURIComponent(String(providerId.value))}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { showEditNodeModal.value = false; await fetchDetailConnections(); }
    else modelsTestError.value = data.error || "Failed to update provider node";
  } catch { modelsTestError.value = "Failed to update provider node"; }
}
async function handleTestModel(modelId) {
  if (testingModelIds.value.has(modelId)) return;
  testingModelIds.value = new Set(testingModelIds.value).add(modelId);
  try {
    const res = await fetch("/api/models/test", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ model: `${providerStorageAlias.value}/${modelId}` }) });
    const data = await res.json().catch(() => ({}));
    modelTestResults.value = { ...modelTestResults.value, [modelId]: data.ok ? "ok" : "error" };
    modelsTestError.value = data.ok ? "" : (data.error || "Model not reachable");
  } catch { modelTestResults.value = { ...modelTestResults.value, [modelId]: "error" }; modelsTestError.value = "Network error"; }
  finally { const next = new Set(testingModelIds.value); next.delete(modelId); testingModelIds.value = next; }
}
async function handleRunOneByOneTest() {
  if (oneByOneRunning.value || connections.value.length === 0) return;
  const queuedState = Object.fromEntries(connections.value.map((c) => [c.id, { state: "queued", error: null }]));
  stopOneByOneRef.current = false;
  oneByOneRunning.value = true; oneByOneStopping.value = false; oneByOneCurrentConnectionId.value = null;
  oneByOneResults.value = queuedState;
  oneByOneSummary.value = { total: connections.value.length, completed: 0, passed: 0, failed: 0, stopped: false };
  let passed = 0; let failed = 0;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  try {
    for (let index = 0; index < connections.value.length; index += 1) {
      if (stopOneByOneRef.current) { oneByOneSummary.value = { total: connections.value.length, completed: index, passed, failed, stopped: true }; break; }
      const connection = connections.value[index];
      oneByOneCurrentConnectionId.value = connection.id;
      oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: "testing", error: null } };
      try {
        const res = await fetch(`/api/providers/${encodeURIComponent(connection.id)}/test`, { method: "POST", credentials: "same-origin" });
        const data = await res.json().catch(() => ({}));
        const valid = !!data.valid;
        if (valid) passed += 1; else failed += 1;
        oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: valid ? "success" : "failed", error: valid ? null : (data.error || null) } };
      } catch (error) {
        failed += 1;
        oneByOneResults.value = { ...oneByOneResults.value, [connection.id]: { state: "failed", error: error?.message || "Test failed" } };
      }
      oneByOneSummary.value = { total: connections.value.length, completed: index + 1, passed, failed, stopped: false };
      if (index < connections.value.length - 1) await sleep(300);
    }
  } finally {
    oneByOneCurrentConnectionId.value = null;
    oneByOneRunning.value = false; oneByOneStopping.value = false;
  }
}
function handleStopOneByOneTest() {
  if (!oneByOneRunning.value) return;
  stopOneByOneRef.current = true;
  oneByOneStopping.value = true;
}
async function handleImportQoderModels() {
  if (importingQoderModels.value) return;
  const activeConnection = connections.value.find((c) => c.isActive !== false);
  if (!activeConnection) { window.alert("Please add an active Qoder connection first"); return; }
  importingQoderModels.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(activeConnection.id)}/models`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { window.alert(data.error || "Failed to fetch models"); return; }
    const models = Array.isArray(data.models) ? data.models : [];
    if (!models.length) { window.alert("No models returned"); return; }
    for (const model of models) {
      const id = String(model.id || "").replace(/^(qoder-cn|qoder)\//, "");
      if (!id) continue;
      const saved = await fetch("/api/models/custom", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerAlias: providerStorageAlias.value, id, type: "llm", name: model.name || id }) });
      if (!saved.ok) { const error = await saved.json().catch(() => ({})); throw new Error(error.error || "Failed to save model"); }
    }
    await fetchCustomModelsPage();
    window.dispatchEvent(new CustomEvent("customModelChanged"));
    window.alert(`Successfully updated ${models.length} models`);
  } catch (error) { window.alert(`Error fetching models: ${error?.message || error}`); }
  finally { importingQoderModels.value = false; }
}
async function handleImportClineModels() {
  if (importingClineModels.value) return;
  const activeConnection = connections.value.find((c) => c.isActive !== false);
  if (!activeConnection) { window.alert("Please add an active Cline connection first"); return; }
  importingClineModels.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(activeConnection.id)}/models`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { window.alert(data.error || "Failed to fetch models"); return; }
    const models = Array.isArray(data.models) ? data.models : [];
    if (!models.length) { window.alert("No models returned"); return; }
    let importedCount = 0;
    for (const model of models) {
      const modelId = model.id || model.name;
      if (!modelId) continue;
      const alreadyExists = customModels.value.some((e) => e.providerAlias === providerStorageAlias.value && e.id === modelId && (e.kind || e.type || "llm") === "llm") || Object.values(modelAliases.value).includes(`${providerStorageAlias.value}/${modelId}`);
      if (alreadyExists) continue;
      await handleAddCustomModelPage(modelId, "llm", providerStorageAlias.value);
      importedCount += 1;
    }
    if (importedCount === 0) window.alert("All models already exist, no new models added");
    else window.alert(`Successfully added ${importedCount} models`);
  } catch (error) { window.alert(`Error fetching models: ${error?.message || error}`); }
  finally { importingClineModels.value = false; }
}
function postDisabled(ids) {
  return fetch("/api/models/disabled", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ providerAlias: providerStorageAlias.value, ids: [...ids] }),
  }).then((r) => (r.ok ? true : Promise.reject(new Error("disabled failed"))));
}
async function handleDisableModel(modelId) {
  const snapshot = [...disabledModelIds.value];
  if (!disabledModelIds.value.includes(modelId)) disabledModelIds.value = [...disabledModelIds.value, modelId];
  try {
    await postDisabled([modelId]);
  } catch {
    disabledModelIds.value = snapshot;
  }
}
async function handleEnableModel(modelId) {
  const snapshot = [...disabledModelIds.value];
  disabledModelIds.value = disabledModelIds.value.filter((id) => id !== modelId);
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(providerStorageAlias.value)}&id=${encodeURIComponent(modelId)}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) throw new Error("restore failed");
  } catch {
    disabledModelIds.value = snapshot;
  }
}
function handleDisableAll(ids) {
  if (!ids.length) return;
  confirmState.value = {
    title: "Disable All Models",
    message: `Disable all ${ids.length} model(s)?`,
    onConfirm: async () => {
      confirmState.value = null;
      const snapshot = [...disabledModelIds.value];
      disabledModelIds.value = [...new Set([...disabledModelIds.value, ...ids])];
      try {
        await postDisabled(ids);
      } catch {
        disabledModelIds.value = snapshot;
      }
    },
  };
}
async function handleEnableAll() {
  const snapshot = [...disabledModelIds.value];
  if (!snapshot.length) return;
  disabledModelIds.value = [];
  try {
    const res = await fetch(`/api/models/disabled?providerAlias=${encodeURIComponent(providerStorageAlias.value)}&ids=${encodeURIComponent(JSON.stringify(snapshot))}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) throw new Error("restore all failed");
  } catch {
    disabledModelIds.value = snapshot;
  }
}
function handleDeleteNode() {
  confirmState.value = {
    title: "Delete Compatible Node",
    message: `Delete this ${isAnthropicCompatible.value ? "Anthropic" : "OpenAI"} Compatible node?`,
    onConfirm: async () => {
      confirmState.value = null;
      try {
        const res = await fetch(`/api/provider-nodes/${encodeURIComponent(providerId.value)}`, { method: "DELETE", credentials: "same-origin" });
        if (res.ok) router.push("/dashboard/providers");
        else {
          const data = await res.json().catch(() => ({}));
          modelsTestError.value = data?.error || `HTTP ${res.status}`;
        }
      } catch (e) {
        modelsTestError.value = e?.message || "Error deleting provider node";
      }
    },
  };
}
async function saveAutoPing(next) {
  const autoPingSettingsKey = AUTO_PING_SETTINGS_KEYS[providerId.value];
  if (!autoPingSettingsKey) return;
  const snapshot = autoPing.value;
  autoPing.value = next;
  try {
    const res = await fetch("/api/settings", { method: "PATCH", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ [autoPingSettingsKey]: next }) });
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      throw new Error(data?.error || `HTTP ${res.status}`);
    }
  } catch (e) {
    autoPing.value = snapshot;
    modelsTestError.value = e?.message || "Error saving auto-ping config";
  }
}
function handleSaveAutoPing(connectionId, result) {
  void saveAutoPing({
    ...autoPing.value,
    connections: { ...autoPing.value.connections, [connectionId]: result.reactive },
    schedules: { ...autoPing.value.schedules, [connectionId]: result.schedule },
  });
  scheduleConnection.value = null;
}
function handleThinkingModeChange(value) {
  thinkingMode.value = value;
  void saveThinkingConfig(value);
}
function existingAliasFor(model) {
  const full = `${providerStorageAlias.value}/${model.id}`;
  const old = `${providerId.value}/${model.id}`;
  return Object.entries(modelAliases.value).find(([, m]) => m === full || m === old)?.[0];
}
const suggestedNotAdded = computed(() => {
  if (!suggestedModels.value.length) return [];
  const added = new Set([...Object.values(modelAliases.value), ...customModelRows.value.map((r) => r.fullModel)]);
  const hardcoded = new Set(models.value.map((m) => m.id));
  return suggestedModels.value.filter((m) => !added.has(`${providerStorageAlias.value}/${m.id}`) && !hardcoded.has(m.id));
});
const allModelIds = computed(() => [...allModels.value].map((m) => m.id));
const activeModelIds = computed(() => allModelIds.value.filter((id) => !disabledModelIds.value.includes(id)));
</script>

<template>
  <div v-if="detailLoading" class="flex flex-col gap-8">
    <Loading type="card" />
    <Loading type="card" />
  </div>
  <div v-else-if="providerNodesError || catalogError" role="alert" class="text-center py-20 text-sm text-red-700 dark:text-red-400">{{ providerNodesError || catalogError }}</div>
  <div v-else-if="providerNotFound" class="text-center py-20">
    <p class="text-text-muted">Provider not found</p>
    <RouterLink to="/dashboard/providers" class="text-primary mt-4 inline-block">Back to Providers</RouterLink>
  </div>

  <div v-else class="flex min-w-0 flex-col gap-6 px-1 sm:gap-8 sm:px-0">
    <!-- Header -->
    <div class="min-w-0">
      <RouterLink to="/dashboard/providers" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4">
        <span class="material-symbols-outlined text-lg">arrow_back</span>
        Back to Providers
      </RouterLink>
      <div class="flex min-w-0 items-center gap-3 sm:gap-4">
        <div class="flex size-12 shrink-0 items-center justify-center rounded-lg" :style="{ backgroundColor: `${providerInfo.color}15` }">
          <span v-if="headerImgError || !headerIconPath" class="text-sm font-bold" :style="{ color: providerInfo.color }">
            {{ providerInfo.textIcon || providerInfo.id.slice(0, 2).toUpperCase() }}
          </span>
          <ProviderIcon
            v-else
            :src="headerIconPath"
            :alt="providerInfo.name"
            :size="48"
            class-name="max-h-12 max-w-12 rounded-lg object-contain"
            :fallback-text="providerInfo.textIcon || providerInfo.id.slice(0, 2).toUpperCase()"
            :fallback-color="providerInfo.color"
          />
        </div>
        <div class="min-w-0">
          <div class="flex items-center gap-3 flex-wrap">
            <h1 class="truncate text-2xl font-semibold tracking-tight sm:text-3xl">{{ providerInfo.name }}</h1>
            <a
              v-if="providerInfo.notice?.apiKeyUrl || providerInfo.notice?.signupUrl || providerInfo.website"
              :href="providerInfo.notice?.apiKeyUrl || providerInfo.notice?.signupUrl || providerInfo.website"
              target="_blank"
              rel="noopener noreferrer"
              class="text-xs text-primary hover:underline inline-flex items-center gap-1"
            >
              <span class="material-symbols-outlined text-sm">open_in_new</span>
              {{ providerInfo.notice?.apiKeyUrl ? "Get API Key" : "Sign up / Learn more" }}
            </a>
          </div>
          <p class="text-text-muted">{{ connections.length }} connection{{ connections.length === 1 ? "" : "s" }}</p>
        </div>
      </div>
    </div>

    <!-- ponytail: deprecated notice asal dari registry providerInfo; preview katalog tidak membawa teks ini. -->

    <!-- Compatible node details -->
    <Card v-if="isCompatible && providerNode">
      <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div class="min-w-0">
          <h2 class="text-lg font-semibold">{{ isAnthropicCompatible ? "Anthropic Compatible Details" : "OpenAI Compatible Details" }}</h2>
          <p class="break-all text-sm text-text-muted">
            {{ isAnthropicCompatible ? "Messages API" : providerNode.apiType === "responses" ? "Responses API" : "Chat Completions" }} ·
            {{ (providerNode.baseUrl || "").replace(/\/$/, "") }}/{{ isAnthropicCompatible ? "messages" : providerNode.apiType === "responses" ? "responses" : "chat/completions" }}
          </p>
        </div>
        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <Button size="sm" icon="add" class-name="w-full sm:w-auto" @click="addConnectionError = ''; showAddApiKeyModal = true">Add API Key</Button>
          <Button size="sm" variant="secondary" icon="edit" class-name="w-full sm:w-auto" @click="showEditNodeModal = true">Edit</Button>
          <!-- ponytail: Delete node kini DELETE /api/provider-nodes/{id}; navigasi hanya setelah ok (handleDeleteNode). -->
          <Button size="sm" variant="secondary" icon="delete" class-name="w-full sm:w-auto" @click="handleDeleteNode">Delete</Button>
        </div>
      </div>
    </Card>

    <!-- Connections -->
    <div v-if="isFreeNoAuth">
      <NoAuthProxyCard :provider-id="providerId" :proxy-pools="proxyPools" />
    </div>
    <Card v-else>
      <div class="mb-4 flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <h2 class="text-lg font-semibold">Connections</h2>
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:gap-2">
          <Button v-if="connections.length > 0 && proxyPools.length > 0" size="sm" variant="secondary" icon="lan" @click="openBulkProxyModal">
            Apply Proxy
          </Button>
          <template v-if="connections.length > 0">
            <Button v-if="selectedConnectionIds.length > 0" size="sm" variant="secondary" icon="delete" @click="handleBulkDelete">
              Delete Selected ({{ selectedConnectionIds.length }})
            </Button>
            <!-- ponytail: Test One-by-One nyata POST /api/providers/{id}/test per connection (handleRunOneByOneTest). -->
            <Button size="sm" variant="secondary" icon="sync" :disabled="oneByOneRunning" @click="handleRunOneByOneTest">
              {{ oneByOneRunning ? "Testing One-by-One..." : "Test One-by-One" }}
            </Button>
            <Button v-if="oneByOneRunning" size="sm" variant="ghost" icon="stop" :disabled="oneByOneStopping" @click="handleStopOneByOneTest">
              {{ oneByOneStopping ? "Stopping..." : "Stop" }}
            </Button>
          </template>
          <div class="flex h-9 flex-wrap items-center gap-2">
            <span class="text-[11px] text-text-muted font-medium">Round Robin</span>
            <Toggle :checked="providerStrategy === 'round-robin'" @change="onRoundRobinToggle" />
            <div v-if="providerStrategy === 'round-robin'" class="flex items-center gap-1.5">
              <span class="text-[11px] text-text-muted">Sticky:</span>
              <input
                type="number"
                min="1"
                :value="providerStickyLimit"
                placeholder="1"
                class="h-8 w-14 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:border-brand-500/40"
                @change="onStickyLimitChange($event.target.value)"
              />
            </div>
          </div>
        </div>
      </div>

      <div v-if="connections.length === 0" class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex items-center gap-3">
          <div class="inline-flex items-center justify-center w-9 h-9 rounded-full bg-primary/10 text-primary shrink-0">
            <span class="material-symbols-outlined text-[18px]">{{ isOAuth ? "lock" : "key" }}</span>
          </div>
          <div class="min-w-0">
            <p class="text-sm text-text-muted">No connections yet</p>
            <p v-if="hasDualAuthModes" class="text-xs text-text-muted">Choose {{ oauthConnectionLabel }} or {{ apiKeyConnectionLabel }}.</p>
          </div>
        </div>
        <div class="flex gap-2">
          <template v-if="hasDualAuthModes">
            <Button size="sm" icon="lock" variant="secondary" @click="triggerOAuthConnection">{{ oauthConnectionLabel }}</Button>
            <Button size="sm" icon="key" @click="triggerApiKeyConnection">{{ apiKeyConnectionLabel }}</Button>
          </template>
          <template v-else>
            <WebLoginButton v-if="!isCompatible && WEB_LOGIN_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
            <MinimaxLeaseButton v-if="!isCompatible && MCODE_LEASE_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
            <Button v-if="!isCompatible && providerId === 'iflow'" size="sm" icon="cookie" variant="secondary" @click="showIFlowCookieModal = true">Cookie</Button>
            <Button v-if="providerId === 'codex'" size="sm" icon="playlist_add" variant="secondary" @click="showBulkImportCodex = true">Bulk Add</Button>
            <Button v-if="providerId === 'grok-cli'" size="sm" icon="playlist_add" variant="secondary" @click="showBulkImportGrokCli = true">Bulk Add</Button>
            <Button size="sm" icon="add" @click="triggerAddConnection">
              {{ isCompatible ? "Add API Key" : providerId === "iflow" ? "OAuth" : "Add Connection" }}
            </Button>
          </template>
        </div>
      </div>

      <template v-else>
        <div v-if="oneByOneSummary" class="mb-4 rounded-lg border border-black/10 bg-black/[0.02] px-3 py-2 text-xs text-text-muted dark:border-white/10 dark:bg-white/[0.03]">
          <div class="flex flex-wrap items-center gap-3">
            <span>Total: {{ oneByOneSummary.total }}</span>
            <span>Completed: {{ oneByOneSummary.completed }}</span>
            <span>Passed: {{ oneByOneSummary.passed }}</span>
            <span>Failed: {{ oneByOneSummary.failed }}</span>
            <span v-if="oneByOneSummary.stopped" class="text-amber-600 dark:text-amber-400">Stopped</span>
            <span v-if="oneByOneRunning && oneByOneCurrentConnectionId">
              Running: {{ connections.find((c) => c.id === oneByOneCurrentConnectionId)?.name || oneByOneCurrentConnectionId }}
            </span>
          </div>
        </div>
        <div v-if="connections.length > 0" class="mb-3 flex items-center gap-2 border-b border-black/[0.03] pb-2 dark:border-white/[0.03]">
          <label class="flex cursor-pointer items-center gap-1.5 text-xs text-text-muted hover:text-primary">
            <input
              type="checkbox"
              :checked="allSelected"
              class="h-3.5 w-3.5 rounded border-gray-300 text-primary focus:ring-primary"
              @change="toggleSelectAllConnections"
            />
            Select All
          </label>
        </div>

        <div class="flex min-w-0 flex-col divide-y divide-black/[0.03] dark:divide-white/[0.03] max-h-[500px] overflow-y-auto pr-1">
          <div v-for="(conn, index) in connections" :key="conn.id" class="flex min-w-0 items-stretch">
            <div class="flex shrink-0 items-start pl-1 pt-3 sm:items-center sm:pl-2 sm:pt-0">
              <input
                type="checkbox"
                :checked="selectedConnectionIds.includes(conn.id)"
                class="h-4 w-4 rounded border-gray-300 text-primary focus:ring-primary"
                @change="toggleSelectConnection(conn.id)"
              />
            </div>
            <div class="flex-1 min-w-0">
              <ConnectionRow
                :connection="conn"
                :proxy-pools="proxyPools"
                :is-o-auth="isOAuth"
                :is-first="index === 0"
                :is-last="index === connections.length - 1"
                :on-move-up="() => handleSwapPriority(index, index - 1)"
                :on-move-down="() => handleSwapPriority(index, index + 1)"
                :on-toggle-active="(isActive) => handleUpdateConnectionStatus(conn.id, isActive)"
                :auto-ping="autoPingFor(conn)"
                :on-update-proxy="(proxyPoolId) => handleUpdateProxy(conn.id, proxyPoolId)"
                :on-edit="() => openEdit(conn)"
                :on-delete="() => handleDelete(conn.id)"
                :one-by-one-status="oneByOneResults[conn.id] || null"
              />
            </div>
          </div>
        </div>

        <div v-if="!isCompatible" class="mt-4 grid grid-cols-1 gap-2 sm:flex">
          <WebLoginButton v-if="WEB_LOGIN_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
          <MinimaxLeaseButton v-if="MCODE_LEASE_PROVIDERS.has(providerId)" :provider-id="providerId" :on-connected="fetchDetailConnections" />
          <Button v-if="providerId === 'iflow'" size="sm" icon="cookie" variant="secondary" title="Add connection using browser cookie" class-name="w-full sm:w-auto" @click="showIFlowCookieModal = true">Cookie</Button>
          <Button v-if="providerId === 'codex'" size="sm" icon="playlist_add" variant="secondary" title="Bulk import codex accounts from JSON" class-name="w-full sm:w-auto" @click="showBulkImportCodex = true">Bulk Add</Button>
          <Button v-if="providerId === 'grok-cli'" size="sm" icon="playlist_add" variant="secondary" title="Bulk import Grok CLI accounts from JSON" class-name="w-full sm:w-auto" @click="showBulkImportGrokCli = true">Bulk Add</Button>
          <template v-if="hasDualAuthModes">
            <Button size="sm" icon="lock" variant="secondary" class-name="w-full sm:w-auto" @click="triggerOAuthConnection">{{ oauthConnectionLabel }}</Button>
            <Button size="sm" icon="key" class-name="w-full sm:w-auto" @click="triggerApiKeyConnection">{{ apiKeyConnectionLabel }}</Button>
          </template>
          <Button v-else size="sm" icon="add" class-name="w-full sm:w-auto" @click="triggerAddConnection">Add</Button>
        </div>
      </template>
    </Card>

    <CustomConfigCard :provider-id="providerId" />

    <!-- Models -->
    <Card>
      <div class="mb-4 flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex items-center gap-3">
          <h2 class="flex h-9 items-center text-lg font-semibold">Available Models</h2>
          <div v-if="providerThinkingLevels" class="relative">
            <!-- ponytail: Select thinking-mode lokal dipertahankan (pill h-9 khusus, bukan Select shared) — save kini PATCH /api/settings {providerThinking} (handleThinkingModeChange). -->
            <select
              :value="thinkingMode"
              title="Appends (level) suffix to copied model names"
              class="h-9 cursor-pointer appearance-none rounded-[14px] lg-inset pl-3 pr-8 text-sm text-text-main focus:outline-none"
              @change="handleThinkingModeChange($event.target.value)"
            >
              <option v-for="opt in providerThinkingLevels" :key="opt" :value="opt">{{ `Thinking: ${opt.charAt(0).toUpperCase() + opt.slice(1)}` }}</option>
            </select>
            <span aria-hidden="true" class="material-symbols-outlined pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-[18px] text-text-muted">expand_more</span>
          </div>
        </div>
        <div v-if="!isCompatible" class="flex gap-2">
          <Button v-if="disabledModelIds.length > 0" size="sm" variant="secondary" icon="restart_alt" @click="handleEnableAll">Active All</Button>
          <Button v-if="activeModelIds.length > 0" size="sm" variant="secondary" icon="block" @click="handleDisableAll(activeModelIds)">Disable All</Button>
        </div>
      </div>
      <div v-if="modelsTestError" class="mb-3">
        <p class="text-xs text-red-500 break-words">{{ modelsTestError }}</p>
      </div>
      <p v-if="providerId === 'zed' && liveModelsError" class="text-xs text-red-500 mb-3 break-words">{{ liveModelsError }}</p>

      <CompatibleModelsSection
        v-if="isCompatible"
        :provider-storage-alias="providerStorageAlias"
        :provider-display-alias="providerDisplayAlias"
        :model-aliases="modelAliases"
        :custom-models="customModels"
        :copied="copied"
        :on-copy="copy"
        :on-delete-alias="handleDeleteAliasPage"
        :on-add-custom-model="(modelId, caps) => handleAddCustomModelPage(modelId, 'llm', providerStorageAlias, caps)"
        :on-delete-custom-model="(modelId) => handleDeleteCustomModelPage(modelId, 'llm', providerStorageAlias)"
        :connections="connections"
        :is-anthropic="isAnthropicCompatible"
      />

      <div v-else class="flex flex-wrap gap-3">
        <ModelRow
          v-for="model in customModelRows"
          :key="`${model.source}-${model.fullModel}`"
          :model="{ id: model.id, name: model.name }"
          :full-model="`${providerDisplayAlias}/${model.id}`"
          :copied="copied"
          :on-copy="copy"
          :on-delete-alias="handleDeleteAliasPage"
          :test-status="modelTestResults[model.id]"
          :on-test="connections.length > 0 || isFreeNoAuth ? () => handleTestModel(model.id) : undefined"
          :is-testing="testingModelIds.has(model.id)"
          is-custom
          :is-free="false"
          :caps="capsForModel(model.id)"
          :thinking-suffix="resolveThinkingSuffix(model.id)"
        />
        <ModelRow
          v-for="model in displayModels"
          :key="model.id"
          :model="model"
          :full-model="`${providerDisplayAlias}/${model.id}`"
          :copied="copied"
          :on-copy="copy"
          :on-delete-alias="handleDeleteAliasPage"
          :test-status="modelTestResults[model.id]"
          :on-test="connections.length > 0 || isFreeNoAuth ? () => handleTestModel(model.id) : undefined"
          :is-testing="testingModelIds.has(model.id)"
          :is-free="!!model.isFree"
          :on-disable="() => handleDisableModel(model.id)"
          :caps="capsForModel(model.id)"
          :thinking-suffix="resolveThinkingSuffix(model.id)"
        />

        <button
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-primary/40 px-3 py-2 text-xs text-primary transition-colors hover:border-primary hover:bg-primary/5 sm:w-auto"
          @click="showAddCustomModel = true"
        >
          <span class="material-symbols-outlined text-sm">add</span>
          Add Model
        </button>

        <!-- ponytail: Import Qoder/Cline nyata memuat /api/providers/{id}/models lalu POST /api/models/custom (handleImportQoderModels/handleImportClineModels). -->
        <button
          v-if="(providerId === 'qoder' || providerId === 'qoder-cn') && connections.some((c) => c.isActive !== false)"
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors hover:border-blue-500 hover:bg-blue-500/5 sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed"
          @click="handleImportQoderModels"
        >
          <span class="material-symbols-outlined text-sm" :style="importingQoderModels ? { animation: 'spin 1s linear infinite' } : undefined">
            {{ importingQoderModels ? "progress_activity" : "download" }}
          </span>
          {{ importingQoderModels ? "Fetching..." : "Fetch Qoder Models" }}
        </button>
        <button
          v-if="(providerId === 'cline' || providerId === 'clinepass') && connections.some((c) => c.isActive !== false)"
          type="button"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed border-blue-500/40 px-3 py-2 text-xs text-blue-600 dark:text-blue-400 transition-colors hover:border-blue-500 hover:bg-blue-500/5 sm:w-auto disabled:opacity-50 disabled:cursor-not-allowed"
          @click="handleImportClineModels"
        >
          <span class="material-symbols-outlined text-sm" :style="importingClineModels ? { animation: 'spin 1s linear infinite' } : undefined">
            {{ importingClineModels ? "progress_activity" : "download" }}
          </span>
          {{ importingClineModels ? "Fetching..." : "Import from /models" }}
        </button>

        <div v-if="suggestedNotAdded.length > 0" class="w-full mt-2">
          <p class="text-xs text-text-muted mb-2">Suggested free models (≥200k context):</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="m in suggestedNotAdded"
              :key="m.id"
              type="button"
              class="flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-black/10 dark:border-white/10 text-xs text-text-muted hover:text-primary hover:border-primary/40 hover:bg-primary/5 transition-colors"
              :title="`${m.name} · ${m.contextLength ? `${(m.contextLength / 1000).toFixed(0)}k ctx` : ''}`"
              @click="handleAddCustomModelPage(m.id, 'llm', providerStorageAlias)"
            >
              <span class="material-symbols-outlined text-[13px]">add</span>
              {{ String(m.id).split("/").pop() }}
            </button>
          </div>
        </div>

        <div v-if="disabledDisplayModels.length > 0" class="w-full mt-2">
          <p class="text-xs text-text-muted mb-2">Disabled models ({{ disabledDisplayModels.length }}):</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="m in disabledDisplayModels"
              :key="m.id"
              type="button"
              class="flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-dashed border-black/10 dark:border-white/10 text-xs text-text-muted hover:text-primary hover:border-primary/40 hover:bg-primary/5 transition-colors"
              title="Restore model"
              @click="handleEnableModel(m.id)"
            >
              <span class="material-symbols-outlined text-[13px]">add</span>
              {{ m.id }}
            </button>
          </div>
        </div>
      </div>
    </Card>

    <!-- Bulk proxy modal -->
    <Modal :is-open="showBulkProxyModal" :title="`Apply Proxy (${connections.length} connections)`" @close="closeBulkProxyModal">
      <div class="flex flex-col gap-3">
        <div class="flex flex-col">
          <button
            type="button"
            :disabled="bulkUpdatingProxy || activePools.length === 0"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplyOneToOne"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">sync_alt</span>
            <span class="text-sm text-text-main">One-to-one (rotate)</span>
          </button>
          <button
            type="button"
            :disabled="bulkUpdatingProxy"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplySinglePool(null)"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">link_off</span>
            <span class="text-sm text-text-main">None (unbind all)</span>
          </button>
          <button
            v-for="pool in proxyPools"
            :key="pool.id"
            type="button"
            :disabled="bulkUpdatingProxy || pool.isActive !== true"
            class="flex items-center gap-2 rounded-lg px-3 py-2 text-left transition-colors hover:bg-black/[0.04] dark:hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
            @click="handleApplySinglePool(pool.id)"
          >
            <span class="material-symbols-outlined text-text-muted text-[18px]">lan</span>
            <span class="truncate text-sm text-text-main">{{ pool.name }}</span>
            <span v-if="pool.isActive !== true" class="text-[10px] text-text-muted">(inactive)</span>
          </button>
        </div>
        <p v-if="bulkUpdatingProxy" class="text-xs text-text-muted">Applying...</p>
        <Button variant="ghost" full-width :disabled="bulkUpdatingProxy" @click="closeBulkProxyModal">Cancel</Button>
      </div>
    </Modal>

    <!-- Modals -->
    <KiroOAuthWrapper v-if="providerId === 'kiro'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <CursorAuthModal v-else-if="providerId === 'cursor'" :is-open="showOAuthModal" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <ZedAuthModal v-else-if="providerId === 'zed'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <GitLabAuthModal v-else-if="providerId === 'gitlab'" :is-open="showOAuthModal" :provider-info="providerInfo || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />
    <OAuthModal v-else :is-open="showOAuthModal" :provider="providerId" :provider-info="providerInfo || undefined" :reconnect-connection-id="reconnectConnectionId || undefined" :on-success="handleOAuthSuccess" :on-close="closeOAuthModal" @close="closeOAuthModal" @success="handleOAuthSuccess" @update:is-open="(v) => (showOAuthModal = v)" />

    <XiaomiMimoAuthModal :is-open="showXiaomiMimoModal" :on-success="handleOAuthSuccess" :on-close="() => (showXiaomiMimoModal = false)" @close="showXiaomiMimoModal = false" @update:is-open="(v) => (showXiaomiMimoModal = v)" />

    <IFlowCookieModal v-if="providerId === 'iflow'" :is-open="showIFlowCookieModal" :on-success="handleOAuthSuccess" :on-close="() => (showIFlowCookieModal = false)" @close="showIFlowCookieModal = false" @update:is-open="(v) => (showIFlowCookieModal = v)" />

    <AddApiKeyModal
      :is-open="showAddApiKeyModal"
      :provider="providerId"
      :provider-name="providerInfo.name"
      :is-compatible="isCompatible"
      :is-anthropic="isAnthropicCompatible"
      :auth-type="providerInfo.authType"
      :auth-hint="providerInfo.authHint"
      :website="providerInfo.website"
      :proxy-pools="proxyPools"
      :error="addConnectionError"
      :existing-names="connections.map((c) => c.name).filter(Boolean)"
      :on-save="handleSaveApiKey"
      :on-bulk-done="fetchDetailConnections"
      :on-close="() => { addConnectionError = ''; showAddApiKeyModal = false; }"
    />

    <EditConnectionModal :is-open="showEditModal" :connection="selectedConnection" :proxy-pools="proxyPools" :on-save="handleUpdateConnectionPage" :on-close="() => (showEditModal = false)" :on-reconnect="supportsReconnect ? handleReconnect : undefined" @close="showEditModal = false" @update:is-open="(v) => (showEditModal = v)" />

    <EditCompatibleNodeModal
      v-if="isCompatible"
      :is-open="showEditNodeModal"
      :node="providerNode"
      :on-save="handleUpdateNodePage"
      :on-close="() => (showEditNodeModal = false)"
      :is-anthropic="isAnthropicCompatible"
    />

    <AddCustomModelModal
      v-if="!isCompatible"
      :is-open="showAddCustomModel"
      :provider-alias="providerStorageAlias"
      :provider-display-alias="providerDisplayAlias"
      :on-save="handleSaveCustomFromModal"
      :on-close="() => (showAddCustomModel = false)"
    />

    <BulkImportCodexModal v-if="providerId === 'codex'" :is-open="showBulkImportCodex" :on-close="() => (showBulkImportCodex = false)" :on-success="fetchDetailConnections" />
    <BulkImportGrokCliModal v-if="providerId === 'grok-cli'" :is-open="showBulkImportGrokCli" :on-close="() => (showBulkImportGrokCli = false)" :on-success="fetchDetailConnections" />

    <AutoPingScheduleModal
      v-if="scheduleConnection"
      :is-open="!!scheduleConnection"
      :on-close="() => (scheduleConnection = null)"
      :connection="scheduleConnection"
      :reactive="autoPing.connections[scheduleConnection.id] === true"
      :schedule="autoPing.schedules?.[scheduleConnection.id] || null"
      :on-save="(result) => handleSaveAutoPing(scheduleConnection.id, result)"
    />

    <ConfirmModal
      :is-open="showAgRiskModal"
      title="Risk Notice"
      :message="providerInfo?.deprecationNotice || 'This provider carries a security risk. Continue at your own discretion.'"
      confirm-text="I Understand, Continue"
      cancel-text="Cancel"
      variant="danger"
      @close="showAgRiskModal = false"
      @confirm="handleAgRiskConfirm"
    />

    <ConfirmModal
      :is-open="!!confirmState"
      :title="confirmState?.title || 'Confirm'"
      :message="confirmState?.message"
      variant="danger"
      @close="confirmState = null"
      @confirm="confirmState?.onConfirm?.()"
    />

  </div>
</template>
