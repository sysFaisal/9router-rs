<!-- ponytail: port visual 1:1 dari 9router endpoint/EndpointPageClient.js. Keys/settings nyata via /api/keys + /api/settings; tunnel/tailscale handlers POST /api/tunnel/enable|disable|tailscale-enable|tailscale-disable|tailscale-install lalu refresh GET /api/tunnel/status; error server ditampilkan apa adanya. -->
<script setup>
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import { TUNNEL_BENEFITS, TUNNEL_PING_INTERVAL_MS, TUNNEL_PING_MAX_MS } from "./endpointConstants.vue";
import EndpointRow from "./components/EndpointRow.vue";
import StatusAlert from "./components/StatusAlert.vue";
import Tooltip from "./components/Tooltip.vue";
import SecurityWarning from "./components/SecurityWarning.vue";
import KeyAccessControls from "./components/KeyAccessControls.vue";
import { loadProviderCatalog } from "@/shared/constants/providers.js";
import { PROVIDER_MODELS, loadProviderModels } from "@/shared/constants/models.js";
import KeyLimitFields, { limitFormFromKey, limitFormError, limitPayloadFromForm, formatLimitAmount } from "./components/KeyLimitFields.vue";
import KeyLimitStatus from "./components/KeyLimitStatus.vue";
import Loading from "@/shared/components/Loading.vue";

const API_KEY_NAME_MAX_LENGTH = 100;
const API_KEY_NOTE_MAX_LENGTH = 500;

const props = defineProps({
  machineId: { type: String, default: "" },
});

// Keys nyata dari GET /api/keys; kosong sampai fetch selesai.
const keys = ref([]);
const keysLoading = ref(true);
const showAddModal = ref(false);
const newKeyName = ref("");
const newKeyLimits = ref(limitFormFromKey(null));
const createError = ref("");
const createdKey = ref(null);
const confirmState = ref(null);
const editKey = ref(null);
const editName = ref("");
const editNote = ref("");
const editError = ref("");
const editLimits = ref(limitFormFromKey(null));
const pageError = ref("");
const creating = ref(false);
const savingEdit = ref(false);

// Panel "More info" per key: tampilkan sisa kuota per model sebagai bar.
const moreInfoKeys = ref({});

function toggleMoreInfo(id) {
  moreInfoKeys.value = { ...moreInfoKeys.value, [id]: !moreInfoKeys.value[id] };
}

function modelUsagePercent(status) {
  const ratio = Number(status?.ratio) || 0;
  return Math.min(100, Math.max(0, Math.round(ratio * 100)));
}

function modelLimitType(status) {
  return status?.limit?.type || "usd";
}

function modelLimitTotal(status) {
  return formatLimitAmount(modelLimitType(status), Number(status?.limit?.value) || 0);
}

function modelRemaining(status) {
  const total = Number(status?.limit?.value) || 0;
  const used = Number(status?.used) || 0;
  return formatLimitAmount(modelLimitType(status), Math.max(0, total - used));
}

function modelResetsLabel(status) {
  if (!status?.resetsAt) return "Never resets";
  return `Resets ${new Date(status.resetsAt).toLocaleDateString()}`;
}

const requireApiKeyManaged = ref(false);
const requireLogin = ref(false);
const hasPassword = ref(false);
const tunnelDashboardAccessManaged = ref(false);

// Cloudflare Tunnel state — diisi GET /api/tunnel/status; kosong sampai fetch selesai.
const tunnelEnabledManaged = ref(false);
const tunnelReachable = ref(false);
const tunnelUrl = ref("");
const tunnelPublicUrl = ref("");
const tunnelLoading = ref(false);
const tunnelProgress = ref("");
const tunnelStatus = ref(null);
const showEnableTunnelModal = ref(false);
const showDisableTunnelModal = ref(false);
const tunnelEverReachable = ref(false);

// Tailscale state — diisi GET /api/tunnel/status; kosong sampai fetch selesai.
const tsEnabledManaged = ref(false);
const tsReachable = ref(false);
const tsUrl = ref("");
const tsLoading = ref(false);
const tsProgress = ref("");
const tsStatus = ref(null);
const tsAuthUrl = ref("");
const tsAuthLabel = ref("");
const tsInstalled = ref(null);
const tsInstalling = ref(false);
const tsInstallLog = ref([]);
const tsSudoPassword = ref("");
const tsConnecting = ref(false);
const showTsModal = ref(false);
const showDisableTsModal = ref(false);
const tsEverReachable = ref(false);

const visibleKeys = ref(new Set());
const isRemoteHost = ref(false);
const baseUrl = ref("/v1");

if (typeof window !== "undefined") {
  isRemoteHost.value = !["localhost", "127.0.0.1", "::1"].includes(window.location.hostname);
  baseUrl.value = `${window.location.origin}/v1`;
}

const { copied, copy } = useCopyToClipboard();

// ponytail: helper fetch same-origin lokal; error dari server apa adanya, tidak pernah log nilai key/token.
async function apiJson(path, options = {}) {
  const res = await fetch(path, {
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", ...(options.headers || {}) },
    ...options,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(typeof data?.error === "string" && data.error.trim() ? data.error : "Tidak dapat terhubung ke server.");
  return data;
}
function apiErrorMessage(e) {
  return e?.message || "Tidak dapat terhubung ke server.";
}
async function loadKeys() {
  keysLoading.value = true;
  try {
    const data = await apiJson("/api/keys");
    if (!Array.isArray(data?.keys)) throw new Error("Invalid keys response");
    keys.value = data.keys;
  } catch (e) {
    keys.value = [];
    pageError.value = apiErrorMessage(e);
  } finally {
    keysLoading.value = false;
  }
}
async function loadTunnelStatus() {
  try {
    const res = await fetch("/api/tunnel/status", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    const tunnel = data?.tunnel && typeof data.tunnel === "object" ? data.tunnel : {};
    const tailscale = data?.tailscale && typeof data.tailscale === "object" ? data.tailscale : {};
    tunnelEnabledManaged.value = tunnel.enabled === true || tunnel.running === true;
    tunnelReachable.value = tunnelEnabledManaged.value;
    tunnelUrl.value = typeof tunnel.url === "string" ? tunnel.url : typeof tunnel.publicUrl === "string" ? tunnel.publicUrl : "";
    tunnelPublicUrl.value = tunnelUrl.value;
    tunnelStatus.value = tunnel;
    tunnelEverReachable.value = tunnelReachable.value;
    tsEnabledManaged.value = tailscale.enabled === true || tailscale.running === true;
    tsReachable.value = tsEnabledManaged.value || typeof tailscale.url === "string" && tailscale.url !== "";
    tsUrl.value = typeof tailscale.url === "string" ? tailscale.url : "";
    tsStatus.value = tailscale;
    tsInstalled.value = typeof tailscale.installed === "boolean" ? tailscale.installed : null;
  } catch (e) {
    pageError.value = pageError.value || apiErrorMessage(e);
  }
}
// Katalog picker allowlist key: data yang sama dengan halaman Combo & Vision
// Adapter (koneksi aktif nyata, alias, node compatible, model custom, caps),
// supaya model yang terlihat di Combo juga terlihat di sini.
const accessCombos = ref([]);
const activeProviders = ref([]);
const modelAliases = ref({});
const providerNodes = ref([]);
const customModels = ref([]);
const disabledModels = ref({});
const modelCaps = ref({});
async function loadAccessCatalog() {
  void apiJson("/v1/models")
    .then((val) => {
      const items = Array.isArray(val) ? val : Array.isArray(val?.data) ? val.data : [];
      const caps = {};
      for (const item of items) {
        const id = typeof item?.id === "string" ? item.id : "";
        if (id && item.capabilities && typeof item.capabilities === "object") caps[id] = item.capabilities;
      }
      if (Object.keys(caps).length > 0) modelCaps.value = caps;
    })
    .catch(() => {});

  const [comboRes, provRes, aliasRes, nodesRes, customRes, disabledRes, modelsRes] = await Promise.allSettled([
    apiJson("/api/combos"),
    apiJson("/api/providers"),
    apiJson("/api/models/alias"),
    apiJson("/api/provider-nodes"),
    apiJson("/api/models/custom"),
    apiJson("/api/models/disabled"),
    loadProviderModels(),
    loadProviderCatalog(),
  ]);
  if (modelsRes.status === "fulfilled" && Object.keys(modelCaps.value).length === 0) {
    const seeded = {};
    for (const [alias, list] of Object.entries(PROVIDER_MODELS)) {
      for (const m of list) {
        if (m?.id && m?.caps) {
          seeded[`${alias}/${m.id}`] = m.caps;
          if (!seeded[m.id]) seeded[m.id] = m.caps;
        }
      }
    }
    modelCaps.value = seeded;
  }
  if (comboRes.status === "fulfilled") {
    accessCombos.value = Array.isArray(comboRes.value?.combos) ? comboRes.value.combos : [];
  } else {
    pageError.value = pageError.value || apiErrorMessage(comboRes.reason);
  }
  if (provRes.status === "fulfilled") {
    activeProviders.value = Array.isArray(provRes.value?.connections)
      ? provRes.value.connections.filter((c) => c && c.isActive !== false)
      : [];
  } else {
    pageError.value = pageError.value || apiErrorMessage(provRes.reason);
  }
  if (aliasRes.status === "fulfilled") {
    const a = aliasRes.value?.aliases;
    modelAliases.value = a && typeof a === "object" && !Array.isArray(a) ? a : {};
  } else {
    pageError.value = pageError.value || apiErrorMessage(aliasRes.reason);
  }
  if (nodesRes.status === "fulfilled") {
    providerNodes.value = Array.isArray(nodesRes.value?.nodes) ? nodesRes.value.nodes : [];
  } else {
    pageError.value = pageError.value || apiErrorMessage(nodesRes.reason);
  }
  if (customRes.status === "fulfilled") {
    customModels.value = Array.isArray(customRes.value?.models) ? customRes.value.models : [];
  } else {
    pageError.value = pageError.value || apiErrorMessage(customRes.reason);
  }
  if (disabledRes.status === "fulfilled") {
    const d = disabledRes.value?.disabled;
    disabledModels.value = d && typeof d === "object" && !Array.isArray(d) ? d : {};
  }
}
async function loadSettings() {
  try {
    const data = await apiJson("/api/settings");
    if (typeof data?.requireApiKey === "boolean") requireApiKeyManaged.value = data.requireApiKey;
    if (typeof data?.requireLogin === "boolean") requireLogin.value = data.requireLogin;
    if (typeof data?.hasPassword === "boolean") hasPassword.value = data.hasPassword;
    if (typeof data?.tunnelDashboardAccess === "boolean") tunnelDashboardAccessManaged.value = data.tunnelDashboardAccess;
  } catch (e) {
    pageError.value = pageError.value || apiErrorMessage(e);
  }
}
async function handleRequireApiKeyToggle(value) {
  const prev = requireApiKeyManaged.value;
  requireApiKeyManaged.value = value;
  try {
    await apiJson("/api/settings", { method: "PATCH", body: JSON.stringify({ requireApiKey: value }) });
  } catch {
    requireApiKeyManaged.value = prev;
  }
}
async function handleTunnelDashboardAccessToggle(value) {
  const prev = tunnelDashboardAccessManaged.value;
  tunnelDashboardAccessManaged.value = value;
  try {
    await apiJson("/api/settings", { method: "PATCH", body: JSON.stringify({ tunnelDashboardAccess: value }) });
  } catch {
    tunnelDashboardAccessManaged.value = prev;
  }
}
// Flag unmount: menghentikan loop polling async (pingTunnelHealth, pollProgress,
// pollFunnelEnable) saat komponen dilepas — tanpa ini fetch ghost jalan terus
// setelah navigasi meninggalkan halaman endpoint.
let disposed = false;

onMounted(() => {
  void loadKeys();
  void loadSettings();
  void loadAccessCatalog();
  void loadTunnelStatus();
});

onUnmounted(() => {
  disposed = true;
});

const isLoginUnsafe = computed(() => !requireLogin.value || !hasPassword.value);
const unsafeReason = computed(() =>
  !requireLogin.value
    ? 'Enable "Require login" and set a custom password before activating the tunnel.'
    : "Change the default dashboard password before activating the tunnel.",
);
const currentEndpoint = computed(() => baseUrl.value);
const tunnelEnabled = computed(() => tunnelEnabledManaged.value);
const tsEnabled = computed(() => tsEnabledManaged.value);

function maskKey(fullKey) {
  if (!fullKey || fullKey.length <= 10) return fullKey || "";
  return fullKey.slice(0, 6) + "•".repeat(fullKey.length - 10) + fullKey.slice(-4);
}

function toggleKeyVisibility(keyId) {
  const next = new Set(visibleKeys.value);
  if (next.has(keyId)) next.delete(keyId);
  else next.add(keyId);
  visibleKeys.value = next;
}

function closeAddModal() {
  showAddModal.value = false;
  newKeyName.value = "";
  newKeyLimits.value = limitFormFromKey(null);
  createError.value = "";
}

async function handleCreateKey() {
  if (creating.value || !newKeyName.value.trim()) return;
  const invalid = limitFormError(newKeyLimits.value);
  if (invalid) {
    createError.value = invalid;
    return;
  }
  creating.value = true;
  createError.value = "";
  try {
    const data = await apiJson("/api/keys", {
      method: "POST",
      body: JSON.stringify({ name: newKeyName.value.trim(), ...limitPayloadFromForm(newKeyLimits.value) }),
    });
    if (typeof data?.key === "string" && data.key) createdKey.value = data.key;
    closeAddModal();
    await loadKeys();
  } catch (e) {
    createError.value = apiErrorMessage(e);
  } finally {
    creating.value = false;
  }
}

function handleDeleteKey(id) {
  confirmState.value = {
    title: "Delete API Key",
    message: "Delete this API key?",
    variant: "danger",
    onConfirm: async () => {
      confirmState.value = null;
      pageError.value = "";
      try {
        await apiJson(`/api/keys/${id}`, { method: "DELETE" });
        keys.value = keys.value.filter((k) => k.id !== id);
        const next = new Set(visibleKeys.value);
        next.delete(id);
        visibleKeys.value = next;
      } catch (e) {
        pageError.value = apiErrorMessage(e);
      }
    },
  };
}

async function handleToggleKey(id, isActive) {
  pageError.value = "";
  try {
    await apiJson(`/api/keys/${id}`, { method: "PUT", body: JSON.stringify({ isActive }) });
    keys.value = keys.value.map((k) => (k.id === id ? { ...k, isActive } : k));
  } catch (e) {
    pageError.value = apiErrorMessage(e);
    await loadKeys();
  }
}

async function handleUpdateKeyAccess(id, access) {
  try {
    const data = await apiJson(`/api/keys/${id}`, { method: "PUT", body: JSON.stringify({ access }) });
    const nextAccess = data?.key?.access || access;
    keys.value = keys.value.map((k) => (k.id === id ? { ...k, access: nextAccess } : k));
  } catch (e) {
    pageError.value = apiErrorMessage(e);
  }
}

function handleEditKey(key) {
  editKey.value = key;
  editName.value = key.name || "";
  editNote.value = key.note || "";
  editLimits.value = limitFormFromKey(key);
  editError.value = "";
}

async function handleSaveKeyEdit() {
  if (!editKey.value || savingEdit.value || !editName.value.trim()) return;
  const invalid = limitFormError(editLimits.value);
  if (invalid) {
    editError.value = invalid;
    return;
  }
  savingEdit.value = true;
  editError.value = "";
  try {
    await apiJson(`/api/keys/${editKey.value.id}`, {
      method: "PUT",
      body: JSON.stringify({
        name: editName.value.trim(),
        note: editNote.value.trim() || null,
        ...limitPayloadFromForm(editLimits.value),
      }),
    });
    editKey.value = null;
    await loadKeys();
  } catch (e) {
    editError.value = apiErrorMessage(e);
  } finally {
    savingEdit.value = false;
  }
}

async function pingTunnelHealth(...urls) {
  tunnelLoading.value = true;
  tunnelProgress.value = "Waiting for tunnel ready...";
  const targets = urls.filter(Boolean).map((u) => `${u}/api/health`);
  const start = Date.now();
  while (Date.now() - start < TUNNEL_PING_MAX_MS) {
    if (disposed) return;
    await new Promise((r) => setTimeout(r, TUNNEL_PING_INTERVAL_MS));
    const ok = await Promise.any(targets.map(async (h) => {
      const p = await fetch(h, { mode: "cors", cache: "no-store" });
      if (p.ok) return true;
      throw new Error("not ready");
    })).catch(() => false);
    if (ok) {
      tunnelEnabledManaged.value = true;
      tunnelLoading.value = false;
      tunnelProgress.value = "";
      return true;
    }
    if ((Date.now() - start) % 10000 < TUNNEL_PING_INTERVAL_MS) {
      try {
        const statusRes = await fetch("/api/tunnel/status", { credentials: "same-origin" });
        if (statusRes.ok) {
          const status = await statusRes.json().catch(() => ({}));
          if (!status.tunnel?.enabled) {
            tunnelStatus.value = { type: "error", message: "Tunnel process stopped unexpectedly." };
            tunnelLoading.value = false;
            tunnelProgress.value = "";
            return false;
          }
        }
      } catch { /* ignore */ }
    }
  }
  tunnelStatus.value = { type: "error", message: "Tunnel created but not reachable. Please try again." };
  tunnelLoading.value = false;
  tunnelProgress.value = "";
  return false;
}

async function handleEnableTunnel() {
  showEnableTunnelModal.value = false;
  tunnelLoading.value = true;
  tunnelStatus.value = null;
  tunnelProgress.value = "Creating tunnel...";
  let polling = true;
  const pollProgress = async () => {
    while (polling && !disposed) {
      try {
        const r = await fetch("/api/tunnel/status", { credentials: "same-origin" });
        if (r.ok) {
          const s = await r.json().catch(() => ({}));
          if (s.download?.downloading) tunnelProgress.value = `Downloading cloudflared... ${s.download.progress}%`;
          else if (polling && !disposed) tunnelProgress.value = "Creating tunnel...";
        }
      } catch { /* ignore */ }
      await new Promise((r) => setTimeout(r, 1000));
    }
  };
  pollProgress();
  try {
    const res = await fetch("/api/tunnel/enable", { method: "POST", credentials: "same-origin" });
    polling = false;
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      tunnelStatus.value = { type: "error", message: data.error || "Failed to enable tunnel" };
      return;
    }
    const url = data.tunnelUrl;
    if (!url) {
      tunnelStatus.value = { type: "error", message: "No tunnel URL returned" };
      return;
    }
    tunnelUrl.value = url;
    tunnelPublicUrl.value = data.publicUrl || "";
    await pingTunnelHealth(data.publicUrl, url);
  } catch (error) {
    tunnelStatus.value = { type: "error", message: error.message };
  } finally {
    polling = false;
    tunnelLoading.value = false;
    tunnelProgress.value = "";
    await loadTunnelStatus();
  }
}

async function handleDisableTunnel() {
  tunnelLoading.value = true;
  tunnelStatus.value = null;
  try {
    const res = await fetch("/api/tunnel/disable", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      tunnelEnabledManaged.value = false;
      tunnelUrl.value = "";
      showDisableTunnelModal.value = false;
      tunnelStatus.value = { type: "success", message: "Tunnel disabled" };
    } else {
      tunnelStatus.value = { type: "error", message: data.error || "Failed to disable tunnel" };
    }
  } catch (error) {
    tunnelStatus.value = { type: "error", message: error.message };
  } finally {
    tunnelLoading.value = false;
    await loadTunnelStatus();
  }
}

async function checkTailscaleInstalled() {
  tsInstalled.value = null;
  try {
    const res = await fetch("/api/tunnel/tailscale-check", { credentials: "same-origin" });
    if (res.ok) {
      const data = await res.json().catch(() => ({}));
      tsInstalled.value = data.installed;
      return data;
    }
  } catch { /* ignore */ }
  tsInstalled.value = false;
  return { installed: false };
}

async function handleInstallTailscale() {
  tsInstalling.value = true;
  tsStatus.value = null;
  tsInstallLog.value = [];
  try {
    const res = await fetch("/api/tunnel/tailscale-install", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ sudoPassword: tsSudoPassword.value }),
    });
    tsSudoPassword.value = "";
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const parts = buffer.split("\n\n");
      buffer = parts.pop() || "";
      for (const part of parts) {
        const lines = part.split("\n");
        let event = "progress";
        let data = null;
        for (const line of lines) {
          if (line.startsWith("event: ")) event = line.slice(7).trim();
          if (line.startsWith("data: ")) {
            try { data = JSON.parse(line.slice(6)); } catch { /* skip */ }
          }
        }
        if (!data) continue;
        if (event === "progress") {
          tsInstallLog.value = [...tsInstallLog.value.slice(-50), data.message];
        } else if (event === "done") {
          tsInstalled.value = true;
          tsInstalling.value = false;
          showTsModal.value = false;
          handleConnectTailscale();
          return;
        } else if (event === "error") {
          tsStatus.value = { type: "error", message: data.error || "Install failed" };
        }
      }
    }
  } catch (e) {
    tsStatus.value = { type: "error", message: e.message };
  } finally {
    tsInstalling.value = false;
    await loadTunnelStatus();
  }
}

async function pingTsHealth(url) {
  tsProgress.value = "Waiting for Tailscale ready...";
  const healthUrl = `${url}/api/health`;
  const start = Date.now();
  while (Date.now() - start < TUNNEL_PING_MAX_MS) {
    await new Promise((r) => setTimeout(r, TUNNEL_PING_INTERVAL_MS));
    try {
      const ping = await fetch(healthUrl, { mode: "no-cors", cache: "no-store" });
      if (ping.ok || ping.type === "opaque") return true;
    } catch { /* not ready yet */ }
  }
  return false;
}

function requestUserAuth(url, label) {
  tsAuthUrl.value = url;
  tsAuthLabel.value = label;
}

async function pollFunnelEnable(enableUrl) {
  requestUserAuth(enableUrl, "Open Funnel Settings");
  tsProgress.value = "Click \"Open Funnel Settings\" to enable Funnel...";
  for (let i = 0; i < 40; i++) {
    if (disposed) return;
    await new Promise((r) => setTimeout(r, 3000));
    try {
      const res = await fetch("/api/tunnel/tailscale-enable", { method: "POST", credentials: "same-origin" });
      const data = await res.json().catch(() => ({}));
      if (res.ok && data.success) {
        clearUserAuth();
        tsUrl.value = data.tunnelUrl || "";
        const ok3 = await pingTsHealth(data.tunnelUrl);
        tsEnabledManaged.value = true;
        tsStatus.value = ok3 ? null : { type: "warning", message: "Connected but not reachable yet." };
        return;
      }
      if (data.funnelNotEnabled) continue;
      if (data.error) {
        clearUserAuth();
        tsStatus.value = { type: "error", message: data.error };
        return;
      }
    } catch { /* retry */ }
  }
  clearUserAuth();
  tsStatus.value = { type: "error", message: "Timed out waiting for Funnel to be enabled." };
}

async function handleConnectTailscale() {
  showTsModal.value = false;
  tsConnecting.value = true;
  tsLoading.value = true;
  tsStatus.value = null;
  tsProgress.value = "Connecting...";
  clearUserAuth();
  try {
    const res = await fetch("/api/tunnel/tailscale-enable", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok && data.success) {
      tsUrl.value = data.tunnelUrl || "";
      const reachable = await pingTsHealth(data.tunnelUrl);
      tsEnabledManaged.value = true;
      tsStatus.value = reachable ? null : { type: "warning", message: "Connected but not reachable yet." };
      return;
    }
    if (data.needsLogin && data.authUrl) {
      requestUserAuth(data.authUrl, "Open Login Page");
      tsProgress.value = "Login required — click \"Open Login Page\" to continue";
      for (let i = 0; i < 40; i++) {
        await new Promise((r) => setTimeout(r, 3000));
        try {
          const r2 = await fetch("/api/tunnel/tailscale-check", { credentials: "same-origin" });
          if (r2.ok) {
            const check = await r2.json().catch(() => ({}));
            if (check.loggedIn) {
              clearUserAuth();
              tsProgress.value = "Starting funnel...";
              const res2 = await fetch("/api/tunnel/tailscale-enable", { method: "POST", credentials: "same-origin" });
              const data2 = await res2.json().catch(() => ({}));
              if (res2.ok && data2.success) {
                tsUrl.value = data2.tunnelUrl || "";
                const ok2 = await pingTsHealth(data2.tunnelUrl);
                tsEnabledManaged.value = true;
                tsStatus.value = ok2 ? null : { type: "warning", message: "Connected but not reachable yet." };
              } else if (data2.funnelNotEnabled && data2.enableUrl) {
                await pollFunnelEnable(data2.enableUrl);
              } else {
                tsStatus.value = { type: "error", message: data2.error || "Failed to start funnel" };
              }
              return;
            }
          }
        } catch { /* retry */ }
      }
      clearUserAuth();
      tsStatus.value = { type: "error", message: "Login timed out. Please try again." };
      return;
    }
    if (data.funnelNotEnabled && data.enableUrl) {
      await pollFunnelEnable(data.enableUrl);
      return;
    }
    tsStatus.value = { type: "error", message: data.error || "Failed to connect" };
  } catch (error) {
    tsStatus.value = { type: "error", message: error.message };
  } finally {
    tsLoading.value = false;
    tsConnecting.value = false;
    tsProgress.value = "";
    clearUserAuth();
    await loadTunnelStatus();
  }
}

async function handleDisableTailscale() {
  tsLoading.value = true;
  tsStatus.value = null;
  try {
    const res = await fetch("/api/tunnel/tailscale-disable", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      tsEnabledManaged.value = false;
      tsUrl.value = "";
      showDisableTsModal.value = false;
      tsStatus.value = { type: "success", message: "Tailscale disabled" };
    } else {
      tsStatus.value = { type: "error", message: data.error || "Failed to disable Tailscale" };
    }
  } catch (e) {
    tsStatus.value = { type: "error", message: e.message };
  } finally {
    tsLoading.value = false;
    await loadTunnelStatus();
  }
}
async function handleOpenTsModal() {
  tsStatus.value = null;
  tsInstallLog.value = [];
  const data = await checkTailscaleInstalled();
  if (data?.installed && data?.hasCachedPassword) {
    handleConnectTailscale();
  } else {
    showTsModal.value = true;
  }
}
function clearUserAuth() {
  tsAuthUrl.value = "";
  tsAuthLabel.value = "";
}

function onEnableTunnelClick() {
  if (isLoginUnsafe.value) {
    tunnelStatus.value = { type: "error", message: `Security required: ${unsafeReason.value}` };
    return;
  }
  if (!requireApiKeyManaged.value) {
    tunnelStatus.value = { type: "error", message: 'Security required: Enable "Require API key" before activating the tunnel.' };
    return;
  }
  showEnableTunnelModal.value = true;
}

function onEnableTsClick() {
  if (isLoginUnsafe.value) {
    tsStatus.value = { type: "error", message: `Security required: ${unsafeReason.value}` };
    return;
  }
  handleOpenTsModal();
}

function onKeyToggleChange(key, checked) {
  if (key.isActive && !checked) {
    confirmState.value = {
      title: "Pause API Key",
      message: `Pause API key "${key.name}"?\n\nThis key will stop working immediately but can be resumed later.`,
      variant: "danger",
      onConfirm: () => {
        confirmState.value = null;
        handleToggleKey(key.id, checked);
      },
    };
  } else {
    handleToggleKey(key.id, checked);
  }
}

function onConfirmModalClose() {
  confirmState.value = null;
}

function onConfirmModalConfirmed() {
  const fn = confirmState.value?.onConfirm;
  confirmState.value = null;
  if (typeof fn === "function") fn();
}

watch(
  [showTsModal, tsInstalling],
  () => {},
  { immediate: false },
);
</script>

<template>
  <div class="flex flex-col gap-8">
    <!-- Endpoint Card -->
    <Card class-name="lg-pane">
      <h2 class="text-lg font-semibold mb-4 flex items-center gap-2">
        <span class="material-symbols-outlined text-text-muted">api</span>
        API Endpoint
      </h2>

      <div class="flex flex-col gap-2.5">
        <EndpointRow
          label="Local"
          :url="currentEndpoint"
          copy-id="local_url"
          :copied="copied"
          @copy="copy"
        />

        <!-- Cloudflare Tunnel -->
        <div class="flex items-center gap-2">
          <span :class="['flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px]', tunnelEnabled ? 'text-primary' : 'text-text-muted']">Tunnel</span>
          <template v-if="tunnelEnabled && !tunnelLoading && tunnelReachable">
            <Input :model-value="`${tunnelPublicUrl || tunnelUrl}/v1`" readonly aria-label="Tunnel endpoint URL" class-name="flex-1 font-mono text-sm" input-class-name="h-9 py-0" />
            <button
              type="button"
              aria-label="Copy tunnel URL"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
              @click="copy(`${tunnelPublicUrl || tunnelUrl}/v1`, 'tunnel_url')"
            >
              <span class="material-symbols-outlined text-[18px]">{{ copied === 'tunnel_url' ? 'check' : 'content_copy' }}</span>
            </button>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Disable Tunnel"
              aria-label="Disable tunnel"
              @click="showDisableTunnelModal = true"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tunnelEnabled && !tunnelLoading && !tunnelReachable">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-amber-300 bg-amber-500/5 px-3 text-sm text-amber-600 dark:border-amber-800 dark:text-amber-400">
              <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
              {{ tunnelEverReachable ? 'Tunnel reconnecting...' : 'Tunnel checking...' }}
            </div>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Disable Tunnel"
              aria-label="Disable tunnel"
              @click="showDisableTunnelModal = true"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tunnelLoading">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 text-sm text-text-muted">
              <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
              {{ tunnelProgress || 'Creating tunnel...' }}
            </div>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Stop"
              aria-label="Stop"
              @click="tunnelLoading = false; tunnelProgress = ''"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tunnelStatus?.type === 'error'">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-red-300 bg-red-500/5 px-3 text-sm text-red-600 dark:border-red-800 dark:text-red-400">
              <span class="material-symbols-outlined text-sm">error</span>
              {{ tunnelStatus.message }}
            </div>
            <Button size="md" variant="primary" icon="cloud_upload" class-name="lg-btn-compact" @click="showEnableTunnelModal = true">Enable</Button>
          </template>
          <Button
            v-else
            size="md"
            variant="primary"
            icon="cloud_upload"
            class-name="lg-btn-compact"
            @click="onEnableTunnelClick"
          >Enable</Button>
        </div>

        <!-- Tailscale -->
        <div class="flex items-center gap-2">
          <span :class="['flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px]', tsEnabled ? 'text-primary' : 'text-text-muted']">Tailscale</span>
          <template v-if="tsEnabled && !tsLoading && tsReachable">
            <Input :model-value="`${tsUrl}/v1`" readonly aria-label="Tailscale endpoint URL" class-name="flex-1 font-mono text-sm" input-class-name="h-9 py-0" />
            <button
              type="button"
              aria-label="Copy Tailscale URL"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
              @click="copy(`${tsUrl}/v1`, 'ts_url')"
            >
              <span class="material-symbols-outlined text-[18px]">{{ copied === 'ts_url' ? 'check' : 'content_copy' }}</span>
            </button>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Disable Tailscale"
              aria-label="Disable Tailscale"
              @click="showDisableTsModal = true"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tsEnabled && !tsLoading && !tsReachable">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-amber-300 bg-amber-500/5 px-3 text-sm text-amber-600 dark:border-amber-800 dark:text-amber-400">
              <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
              {{ tsEverReachable ? 'Tailscale reconnecting...' : 'Tailscale checking...' }}
            </div>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Disable Tailscale"
              aria-label="Disable Tailscale"
              @click="showDisableTsModal = true"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tsLoading || tsConnecting">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-border bg-surface-2 px-3 text-sm text-text-muted">
              <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
              {{ tsProgress || 'Connecting...' }}
            </div>
            <Button
              v-if="tsAuthUrl"
              size="sm"
              variant="secondary"
              icon="open_in_new"
              @click="clearUserAuth"
            >{{ tsAuthLabel || 'Open' }}</Button>
            <button
              type="button"
              class="flex size-9 shrink-0 items-center justify-center rounded-lg text-red-500 transition-colors hover:bg-red-500/10"
              title="Stop"
              aria-label="Stop"
              @click="tsLoading = false; tsConnecting = false; tsProgress = ''; clearUserAuth()"
            >
              <span class="material-symbols-outlined text-[18px]">power_settings_new</span>
            </button>
          </template>
          <template v-else-if="tsStatus?.type === 'error'">
            <div class="flex h-9 flex-1 items-center gap-2 rounded-lg border border-red-300 bg-red-500/5 px-3 text-sm text-red-600 dark:border-red-800 dark:text-red-400">
              <span class="material-symbols-outlined text-sm">error</span>
              {{ tsStatus.message }}
            </div>
            <Button size="md" variant="primary" icon="vpn_lock" class-name="lg-btn-compact" @click="handleOpenTsModal">Enable</Button>
          </template>
          <Button
            v-else
            size="md"
            variant="primary"
            icon="vpn_lock"
            class-name="lg-btn-compact"
            @click="onEnableTsClick"
          >Enable</Button>
        </div>
      </div>

      <div v-if="isLoginUnsafe && !tunnelEnabled && !tsEnabled" class="mt-4">
        <SecurityWarning
          :message="unsafeReason"
          :action="{ label: 'Open settings', href: '/dashboard/profile' }"
        />
      </div>

      <div v-if="tunnelEnabled || tsEnabled" class="mt-4 flex flex-col gap-2">
        <SecurityWarning
          v-if="!requireApiKeyManaged"
          message="Require API key is disabled — your endpoint is publicly accessible without authentication."
          :action="{ label: 'Enable', href: '#require-api-key' }"
        />
        <SecurityWarning
          v-if="!requireLogin || !hasPassword"
          :message="!requireLogin ? 'Require login is disabled — anyone can access your dashboard via tunnel.' : 'Dashboard uses the default password — change it in Profile settings.'"
          :action="{ label: !requireLogin ? 'Enable' : 'Change password', href: '/dashboard/profile' }"
        />
      </div>

      <div v-if="tunnelEnabled || tsEnabled" class="mt-4 pt-4 border-t border-border flex items-center gap-3">
        <Toggle :checked="tunnelDashboardAccessManaged" @change="handleTunnelDashboardAccessToggle" />
        <div class="flex items-center gap-1.5">
          <p class="font-medium text-sm">Allow dashboard access via tunnel</p>
          <Tooltip text="When enabled, the dashboard can be accessed through your tunnel or Tailscale URL (login still required). When disabled, dashboard access via tunnel/Tailscale is completely blocked." />
        </div>
      </div>
    </Card>

    <!-- API Keys -->
    <Card id="require-api-key" class-name="lg-pane">
      <div class="flex items-center justify-between mb-4">
        <h2 class="text-lg font-semibold flex items-center gap-2">
          <span class="material-symbols-outlined text-text-muted">vpn_key</span>
          API Keys
        </h2>
        <Button v-if="keys.length > 0" icon="add" @click="showAddModal = true">Create Key</Button>
      </div>

      <div class="flex items-center justify-between pb-4 mb-4 border-b border-border">
        <div>
          <p class="font-medium">Require API key</p>
          <p class="text-sm text-text-muted">Requests without a valid key will be rejected</p>
        </div>
        <Toggle :checked="requireApiKeyManaged" @change="handleRequireApiKeyToggle" />
      </div>

      <div v-if="!requireApiKeyManaged" class="mb-4 -mt-2">
        <SecurityWarning message="Endpoint is exposed without an API key." />
      </div>
      <p v-if="pageError" role="alert" class="mb-3 rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ pageError }}</p>

      <div v-if="keysLoading" class="flex flex-col gap-8">
        <Loading type="card" />
        <Loading type="card" />
      </div>
        <div v-else-if="keys.length === 0" class="text-center py-12">
        <div class="inline-flex items-center justify-center w-16 h-16 rounded-full bg-primary/10 text-primary mb-4">
          <span class="material-symbols-outlined text-[32px]">vpn_key</span>
        </div>
        <p class="text-text-main font-medium mb-1">No API keys yet</p>
        <p class="text-sm text-text-muted mb-4">Create your first API key to get started</p>
        <Button icon="add" @click="showAddModal = true">Create Key</Button>
      </div>

      <div v-else class="flex flex-col">
        <div
          v-for="key in keys"
          :key="key.id"
          :class="['group grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-2 py-3.5 border-b border-black/[0.03] dark:border-white/[0.03] last:border-b-0', key.isActive === false ? 'opacity-60' : '']"
        >
          <div class="min-w-0">
            <div class="flex min-w-0 items-center gap-2">
              <p class="truncate text-sm font-medium">{{ key.name }}</p>
              <span
                v-if="key.isActive === false"
                class="rounded-full bg-orange-500/10 px-2 py-0.5 text-[10px] font-medium text-orange-600 dark:text-orange-400"
              >Paused</span>
              <KeyLimitStatus variant="badge" :status="key.limitStatus" />
            </div>
            <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1.5">
              <code class="min-w-0 break-all font-mono text-xs text-text-muted">{{ visibleKeys.has(key.id) ? key.key : maskKey(key.key) }}</code>
              <div class="flex shrink-0 items-center">
                <button
                  type="button"
                  :aria-label="visibleKeys.has(key.id) ? 'Hide key' : 'Show key'"
                  :title="visibleKeys.has(key.id) ? 'Hide key' : 'Show key'"
                  class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
                  @click="toggleKeyVisibility(key.id)"
                >
                  <span class="material-symbols-outlined text-[16px]">{{ visibleKeys.has(key.id) ? 'visibility_off' : 'visibility' }}</span>
                </button>
                <button
                  type="button"
                  aria-label="Copy API key"
                  class="flex size-7 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
                  @click="copy(key.key, key.id)"
                >
                  <span class="material-symbols-outlined text-[16px]">{{ copied === key.id ? 'check' : 'content_copy' }}</span>
                </button>
              </div>
            </div>
            <p v-if="key.note" class="mt-1.5 truncate text-xs text-text-muted" :title="key.note">{{ key.note }}</p>
          </div>
          <div class="flex items-center gap-1.5">
            <button
              type="button"
              :aria-label="`Edit API key ${key.name}`"
              title="Edit key"
              class="flex size-8 items-center justify-center rounded-full text-text-muted opacity-100 transition-all hover:bg-black/5 hover:text-primary sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 dark:hover:bg-white/5"
              @click="handleEditKey(key)"
            >
              <span class="material-symbols-outlined text-[18px]">edit</span>
            </button>
            <Toggle
              size="sm"
              :checked="key.isActive ?? true"
              :title="key.isActive ? 'Pause key' : 'Resume key'"
              @change="onKeyToggleChange(key, $event)"
            />
            <button
              type="button"
              :aria-label="`Delete API key ${key.name}`"
              class="flex size-8 items-center justify-center rounded-full text-red-500 opacity-100 transition-all hover:bg-red-500/10 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
              @click="handleDeleteKey(key.id)"
            >
              <span class="material-symbols-outlined text-[18px]">delete</span>
            </button>
          </div>
          <div class="col-span-2 flex flex-col items-start gap-y-1.5">
            <div class="flex flex-wrap items-center gap-x-4 gap-y-1.5">
              <span class="text-xs text-text-muted">Created {{ new Date(key.createdAt).toLocaleDateString() }}</span>
              <KeyLimitStatus variant="meter" :status="key.limitStatus" />
              <button
                type="button"
                class="inline-flex shrink-0 items-center gap-0.5 rounded-full px-1.5 py-0.5 text-xs font-medium text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
                :aria-expanded="!!moreInfoKeys[key.id]"
                @click="toggleMoreInfo(key.id)"
              >
                More info
                <span class="material-symbols-outlined text-[15px]">{{ moreInfoKeys[key.id] ? 'expand_less' : 'expand_more' }}</span>
              </button>
            </div>
            <div v-if="key.modelLimitStatuses?.length" class="flex flex-col gap-y-1">
              <div v-for="(ms, index) in key.modelLimitStatuses" :key="index" class="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span class="text-xs font-medium text-text-main">{{ ms.model }}</span>
                <KeyLimitStatus variant="meter" :status="ms" />
              </div>
            </div>
            <KeyAccessControls
              inline
              :api-key="key"
              :active-providers="activeProviders"
              :model-aliases="modelAliases"
              :provider-nodes="providerNodes"
              :custom-models="customModels"
              :disabled-models="disabledModels"
              :model-caps="modelCaps"
              :combos="accessCombos"
              @change="handleUpdateKeyAccess(key.id, $event)"
              @request-restrict="confirmState = { title: 'Restrict API Key', message: `Restrict API key &quot;${key.name}&quot;?\n\nIt will only be able to call the combos and models you add. Until you add one, it can call nothing.`, variant: 'danger', onConfirm: () => { confirmState = null; handleUpdateKeyAccess(key.id, { restricted: true, allow: key.access?.allow || [] }); } }"
            />
            <div v-if="moreInfoKeys[key.id]" class="mt-2 flex w-full flex-col gap-3 rounded-lg border border-black/5 bg-black/[0.015] p-3 dark:border-white/10 dark:bg-white/[0.02]">
              <template v-if="key.modelLimitStatuses?.length">
                <div v-for="(ms, index) in key.modelLimitStatuses" :key="index" class="flex flex-col gap-1">
                  <div class="flex min-w-0 items-center justify-between gap-2">
                    <span class="truncate text-xs font-medium text-text-main" :title="ms.model">{{ ms.model }}</span>
                    <span class="shrink-0 text-[11px] text-text-muted">
                      {{ modelUsagePercent(ms) }}% used · {{ modelRemaining(ms) }} left of {{ modelLimitTotal(ms) }}
                    </span>
                  </div>
                  <div class="h-1.5 w-full overflow-hidden rounded-full bg-black/10 dark:bg-white/10">
                    <div class="h-full rounded-full bg-orange-500 transition-all duration-300" :style="{ width: `${modelUsagePercent(ms)}%` }" />
                  </div>
                  <span class="text-[10px] text-text-muted">{{ modelResetsLabel(ms) }}</span>
                </div>
              </template>
              <p v-else class="text-xs text-text-muted">
                No per-model caps yet. Add one from Edit to track remaining tokens/USD per model.
              </p>
            </div>
          </div>
        </div>
      </div>
    </Card>

    <Modal :is-open="showAddModal" title="Create API Key" @close="closeAddModal">
      <div class="flex flex-col gap-4">
        <Input v-model="newKeyName" label="Key Name" placeholder="Production Key" />
        <div class="border-t border-black/5 pt-4 dark:border-white/10">
          <KeyLimitFields id-prefix="new-key" :value="newKeyLimits" @change="(v) => { newKeyLimits = v; createError = ''; }" />
        </div>
        <p v-if="createError" class="text-xs text-red-500">{{ createError }}</p>
        <div class="flex gap-2">
          <Button :disabled="!newKeyName.trim() || creating" :loading="creating" full-width @click="handleCreateKey">Create</Button>
          <Button variant="ghost" full-width @click="closeAddModal">Cancel</Button>
        </div>
      </div>
    </Modal>

    <Modal :is-open="!!editKey" title="Edit API Key" @close="editKey = null">
      <div class="flex flex-col gap-4">
        <Input v-model="editName" label="Key Name" placeholder="Production Key" :maxlength="API_KEY_NAME_MAX_LENGTH" required />
        <div class="flex flex-col gap-1.5">
          <label for="key-note" class="text-sm font-medium text-text-main">Note</label>
          <textarea
            id="key-note"
            v-model="editNote"
            rows="3"
            :maxlength="API_KEY_NOTE_MAX_LENGTH"
            placeholder="What is this key used for?"
            class="w-full resize-y rounded-[14px] lg-inset px-3.5 py-2.5 text-sm text-text-main placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all duration-200 ease-out"
          />
          <p class="text-xs text-text-muted">{{ editNote.length }}/{{ API_KEY_NOTE_MAX_LENGTH }}</p>
        </div>
        <div class="border-t border-black/5 pt-4 dark:border-white/10">
          <KeyLimitFields id-prefix="edit-key" :value="editLimits" @change="(v) => { editLimits = v; editError = ''; }" />
        </div>
        <p v-if="editError" class="text-xs text-red-500">{{ editError }}</p>
        <div class="flex gap-2">
          <Button :disabled="!editName.trim() || savingEdit" :loading="savingEdit" full-width @click="handleSaveKeyEdit">Save</Button>
          <Button variant="ghost" full-width @click="editKey = null">Cancel</Button>
        </div>
      </div>
    </Modal>

    <Modal :is-open="!!createdKey" title="API Key Created" @close="createdKey = null">
      <div class="flex flex-col gap-4">
        <div class="bg-yellow-50 dark:bg-yellow-900/20 border border-yellow-200 dark:border-yellow-800 rounded-lg p-4">
          <p class="text-sm text-yellow-800 dark:text-yellow-200 mb-2 font-medium">Save this key now!</p>
          <p class="text-sm text-yellow-600 dark:text-yellow-300">Store this key securely. You can view or copy it later from the API Keys list.</p>
        </div>
        <div class="flex gap-2">
          <Input :model-value="createdKey || ''" readonly class-name="flex-1 font-mono text-sm" />
          <Button variant="secondary" :icon="copied === 'created_key' ? 'check' : 'content_copy'" @click="copy(createdKey, 'created_key')">
            {{ copied === 'created_key' ? 'Copied!' : 'Copy' }}
          </Button>
        </div>
        <Button full-width @click="createdKey = null">Done</Button>
      </div>
    </Modal>

    <Modal :is-open="showEnableTunnelModal" title="Enable Tunnel" @close="showEnableTunnelModal = false">
      <div class="flex flex-col gap-4">
        <div class="bg-surface-2 border border-border-subtle rounded-lg p-4">
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-text-muted">cloud_upload</span>
            <div>
              <p class="text-sm text-text-main font-medium mb-1">Cloudflare Tunnel</p>
              <p class="text-sm text-text-muted">
                Expose your local 9Router to the internet. No port forwarding, no static IP needed. Share endpoint URL with your team or use it in Cursor, Cline, and other AI tools from anywhere.
              </p>
            </div>
          </div>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div v-for="benefit in TUNNEL_BENEFITS" :key="benefit.title" class="flex flex-col items-center text-center p-3 rounded-lg bg-sidebar/50">
            <span class="material-symbols-outlined text-xl text-primary mb-1">{{ benefit.icon }}</span>
            <p class="text-xs font-semibold">{{ benefit.title }}</p>
            <p class="text-xs text-text-muted">{{ benefit.desc }}</p>
          </div>
        </div>
        <p class="text-xs text-text-muted">Requires outbound port 7844 (TCP/UDP). Connection may take 10-30s.</p>
        <div class="flex gap-2">
          <Button full-width @click="handleEnableTunnel">Start Tunnel</Button>
          <Button variant="ghost" full-width @click="showEnableTunnelModal = false">Cancel</Button>
        </div>
      </div>
    </Modal>

    <Modal :is-open="showDisableTunnelModal" title="Disable Tunnel" aria-label="Disable tunnel" @close="showDisableTunnelModal = false">
      <div class="flex flex-col gap-4">
        <p class="text-sm text-text-muted">The Cloudflare tunnel will be disconnected. Remote access via tunnel URL will stop working.</p>
        <div class="flex gap-2">
          <Button variant="danger" full-width :disabled="tunnelLoading" @click="handleDisableTunnel">{{ tunnelLoading ? 'Disabling...' : 'Disable' }}</Button>
          <Button variant="ghost" full-width :disabled="tunnelLoading" @click="showDisableTunnelModal = false">Cancel</Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showTsModal"
      title="Tailscale Funnel"
      @close="() => { if (!tsInstalling) { showTsModal = false; tsSudoPassword = ''; tsStatus = null; } }"
    >
      <div class="flex flex-col gap-4">
        <p v-if="tsInstalled === null" class="text-sm text-text-muted flex items-center gap-2">
          <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
          Checking...
        </p>
        <div v-if="tsInstalled === false && !tsInstalling" class="flex flex-col gap-3">
          <p class="text-sm text-text-muted">Tailscale is not installed. Install it to enable Funnel.</p>
          <div class="flex gap-2">
            <Button full-width @click="handleInstallTailscale">Install Tailscale</Button>
            <Button variant="ghost" full-width @click="showTsModal = false">Cancel</Button>
          </div>
        </div>
        <div v-if="tsInstalling" class="flex flex-col gap-2">
          <div class="flex items-center gap-2 text-sm text-text-muted">
            <span class="material-symbols-outlined animate-spin text-sm">progress_activity</span>
            Installing Tailscale...
          </div>
          <div v-if="tsInstallLog.length > 0" class="bg-black/5 dark:bg-white/5 rounded p-2 max-h-40 overflow-y-auto font-mono text-xs text-text-muted">
            <div v-for="(line, i) in tsInstallLog" :key="i">{{ line }}</div>
          </div>
        </div>
        <div v-if="tsInstalled === true && !tsInstalling" class="flex flex-col gap-3">
          <div class="flex items-center gap-2 text-sm text-green-600 dark:text-green-400">
            <span class="material-symbols-outlined text-[16px]">check_circle</span>
            Tailscale installed
          </div>
          <div class="flex gap-2">
            <Button full-width @click="handleConnectTailscale">Connect</Button>
            <Button variant="ghost" full-width @click="showTsModal = false">Cancel</Button>
          </div>
        </div>
        <StatusAlert v-if="tsStatus" :status="tsStatus" />
      </div>
    </Modal>

    <Modal :is-open="showDisableTsModal" title="Disable Tailscale" aria-label="Disable Tailscale" @close="showDisableTsModal = false">
      <div class="flex flex-col gap-4">
        <p class="text-sm text-text-muted">Tailscale Funnel will be stopped. Remote access via Tailscale URL will stop working.</p>
        <div class="flex gap-2">
          <Button variant="danger" full-width :disabled="tsLoading" @click="handleDisableTailscale">{{ tsLoading ? 'Disabling...' : 'Disable' }}</Button>
          <Button variant="ghost" full-width :disabled="tsLoading" @click="showDisableTsModal = false">Cancel</Button>
        </div>
      </div>
    </Modal>

    <ConfirmModal
      :is-open="!!confirmState"
      :title="confirmState?.title || 'Confirm'"
      :message="confirmState?.message"
      :variant="confirmState?.variant || 'danger'"
      @close="onConfirmModalClose"
      @confirm="onConfirmModalConfirmed"
    />
  </div>
</template>
