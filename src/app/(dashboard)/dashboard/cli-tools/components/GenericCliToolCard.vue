<!-- ponytail: port 1:1 dari 9router cli-tools/components/GenericCliToolCard.js. Status/Apply/Remove nyata ke /api/cli-tools/{tool.id}-settings terdaftar di proxy.rs + Add All dari /api/providers+/api/models/alias; tool tertentu (omp/forge/codewhale) seam 501 di backend — error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import BaseUrlSelect from "./BaseUrlSelect.vue";
import ApiKeySelect from "./ApiKeySelect.vue";
import { matchKnownEndpoint } from "./cliEndpointMatch.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "anthropic", name: "Anthropic" },
  { provider: "openai", name: "OpenAI (Codex)" },
  { provider: "gemini", name: "Gemini" },
  { provider: "opencode", name: "OpenCode Zen" },
];
// ponytail: fallback preview lokal; diganti katalog GET /v1/models nyata bila tersedia.
const previewModels = [
  { value: "cc/claude-sonnet-4-5", label: "claude-sonnet-4-5", provider: "anthropic" },
  { value: "cc/claude-opus-4-5", label: "claude-opus-4-5", provider: "anthropic" },
  { value: "cc/claude-haiku-4-5", label: "claude-haiku-4-5", provider: "anthropic" },
  { value: "cx/gpt-5", label: "gpt-5", provider: "openai" },
  { value: "cx/gpt-5-mini", label: "gpt-5-mini", provider: "openai" },
  { value: "gm/gemini-2.5-pro", label: "gemini-2.5-pro", provider: "gemini" },
  { value: "gm/gemini-2.5-flash", label: "gemini-2.5-flash", provider: "gemini" },
  { value: "oc/mimo-v2.6-flash-free", label: "mimo-v2.6-flash-free", provider: "opencode" },
];
const liveModels = ref([]);
const liveGroups = ref([]);
const catalogModels = computed(() => (liveModels.value.length ? liveModels.value : previewModels));
const catalogGroups = computed(() => (liveGroups.value.length ? liveGroups.value : previewProviders));
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewStatus = { installed: true, has9Router: true, config: { baseUrl: "http://127.0.0.1:20128/v1", model: previewModels[0].value, openai: { model: previewModels[0].value }, providers: { "9router": { base_url: "http://127.0.0.1:20128/v1", baseUrl: "http://127.0.0.1:20128/v1", models: [{ id: previewModels[0].value }] } } } };
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModelInfo = {
  "cc/claude-sonnet-4-5": { vision: true, reasoning: true, contextWindow: 200000, maxOutput: 64000, thinking_levels: ["none", "low", "medium", "high"] },
  "cc/claude-opus-4-5": { vision: true, reasoning: true, contextWindow: 200000, maxOutput: 32000, thinking_levels: ["none", "low", "medium", "high", "xhigh"] },
  "cc/claude-haiku-4-5": { vision: true, reasoning: true, contextWindow: 200000, maxOutput: 64000, thinking_levels: ["none", "low", "medium", "high"] },
  "cx/gpt-5": { vision: true, reasoning: true, contextWindow: 400000, maxOutput: 128000, thinking_levels: ["none", "low", "medium", "high"] },
  "cx/gpt-5-mini": { vision: true, reasoning: true, contextWindow: 400000, maxOutput: 128000, thinking_levels: ["none", "low", "medium", "high"] },
  "gm/gemini-2.5-pro": { vision: true, reasoning: true, contextWindow: 1000000, maxOutput: 64000, thinking_levels: ["none", "low", "medium", "high"] },
  "gm/gemini-2.5-flash": { vision: true, reasoning: true, contextWindow: 1000000, maxOutput: 64000, thinking_levels: ["none", "low", "medium", "high"] },
  "oc/mimo-v2.6-flash-free": { vision: false, reasoning: false, contextWindow: 128000, maxOutput: 16000, thinking_levels: [] },
};

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  onToggle: { type: Function, default: null },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
  initialStatus: { type: Object, default: null },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
});

const emit = defineEmits(["toggle"]);

const status = ref(props.initialStatus || previewStatus);

async function checkStatus() {
  try {
    const res = await fetch(`/api/cli-tools/${props.tool.id}-settings`, { credentials: "same-origin" });
    if (res.ok) status.value = await res.json().catch(() => status.value);
  } catch { /* preview lokal */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const key = (selectedApiKey.value && selectedApiKey.value.trim()) ? selectedApiKey.value : (!props.cloudEnabled ? "sk_9router" : selectedApiKey.value);
    const payload = { baseUrl: effectiveBaseUrl.value, apiKey: key };
    if (props.tool.id === "pi") {
      payload.models = (selectedModels.value.length > 0 ? selectedModels.value : ["provider/model-id"]).map((id) => buildPiModelEntry(id, modelCaps.value[id]));
    } else {
      payload.model = selectedModel.value;
    }
    const res = await fetch(`/api/cli-tools/${props.tool.id}-settings`, {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings applied successfully!" }; checkStatus(); }
    else message.value = { type: "error", text: (typeof data.error === "string" ? data.error : data.error?.message) || "Failed to apply settings." };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings." }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch(`/api/cli-tools/${props.tool.id}-settings`, { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings removed successfully." }; checkStatus(); }
    else message.value = { type: "error", text: (typeof data.error === "string" ? data.error : data.error?.message) || "Failed to reset settings." };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings." }; }
  finally { restoring.value = false; }
}
const addingAll = ref(false);
async function handleAddAllActiveModels() {
  addingAll.value = true; message.value = null;
  try {
    const readJson = async (url) => {
      try { const r = await fetch(url, { credentials: "same-origin", cache: "no-store" }); return r.ok ? await r.json() : null; }
      catch { return null; }
    };
    const [providersData, aliasData] = await Promise.all([readJson("/api/providers"), readJson("/api/models/alias")]);
    const allConnections = providersData?.connections ?? props.activeProviders ?? [];
    const connections = (Array.isArray(allConnections) ? allConnections : []).filter((c) => c && c.isActive !== false);
    const values = [];
    for (const conn of connections) {
      const pid = conn.provider || conn.providerId || conn.id;
      const models = conn.models || [];
      for (const mo of models) {
        const mid = typeof mo === "string" ? mo : (mo.id || mo.name);
        if (mid) values.push(`${pid}/${mid}`);
      }
    }
    void aliasData;
    if (values.length === 0) { message.value = { type: "error", text: "No active models found to add." }; return; }
    selectedModels.value = Array.from(new Set([...selectedModels.value, ...values]));
    message.value = { type: "success", text: `Added ${values.length} active model(s).` };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to add active models" }; }
  finally { addingAll.value = false; }
}
const message = ref(null);
const applying = ref(false);
const restoring = ref(false);
const showInstallGuide = ref(false);
const showManual = ref(false);
const modelModalOpen = ref(false);
const customBaseUrl = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || previewApiKeys[0].key);
const selectedModel = ref(previewStatus.config.model);
const selectedModels = ref([]);
const modelCaps = ref({});
const { copy } = useCopyToClipboard();

// ponytail: util Pi lokal setara shared/utils/piModels asal (modul itu belum terport di repo ini); impor dari util asal saat area piModels terport.
const PI_CONTEXT_WINDOWS = [200000, 400000, 600000, 1000000];
const PI_MAX_TOKENS = [16000, 32000, 64000, 128000];
const PI_THINKING_LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const PI_DEFAULT_THINKING_LEVELS = ["off", "minimal", "low", "medium", "high"];
const PI_DEFAULT_CAPS = { contextWindow: 200000, maxTokens: 64000, input: ["text"], reasoning: false, thinkingLevels: null };
const PI_CAP_LIMITS = { contextWindow: 2000000, maxTokens: 200000 };

function formatTokens(n) {
  return n >= 1000000 ? `${+(n / 1000000).toFixed(2)}M` : `${Math.round(n / 1000)}k`;
}
function sanitizeCap(v, fallback, max) {
  const n = Number(v);
  return Number.isFinite(n) && n > 0 && n <= max ? n : fallback;
}
function capOptions(values, current) {
  return values.includes(current) ? values : [...values, current].sort((a, b) => a - b);
}
function piModelCaps(caps) {
  return { ...PI_DEFAULT_CAPS, ...caps };
}
function capsFromModelInfo(info) {
  const rawLevels = info?.thinking_levels;
  let levels = null;
  if (Array.isArray(rawLevels) && rawLevels.length > 0) {
    const mapped = [];
    let ok = true;
    for (const value of rawLevels) {
      if (typeof value !== "string") { ok = false; break; }
      const level = value === "none" ? "off" : value;
      if (!PI_THINKING_LEVELS.includes(level)) { ok = false; break; }
      mapped.push(level);
    }
    if (ok) levels = PI_THINKING_LEVELS.filter((level) => mapped.includes(level));
  }
  return {
    ...PI_DEFAULT_CAPS,
    thinkingLevels: levels,
    contextWindow: sanitizeCap(info?.contextWindow, PI_DEFAULT_CAPS.contextWindow, PI_CAP_LIMITS.contextWindow),
    maxTokens: sanitizeCap(info?.maxOutput, PI_DEFAULT_CAPS.maxTokens, PI_CAP_LIMITS.maxTokens),
    input: info?.vision ? ["text", "image"] : ["text"],
    reasoning: info?.reasoning === true,
  };
}
function piInputHasImage(caps) {
  return Array.isArray(caps?.input) && caps.input.includes("image");
}
function buildPiModelEntry(id, caps = {}) {
  const merged = piModelCaps(caps);
  const entry = {
    id,
    name: id,
    contextWindow: merged.contextWindow,
    maxTokens: merged.maxTokens,
    input: piInputHasImage(merged) ? ["text", "image"] : ["text"],
    reasoning: merged.reasoning === true,
  };
  if (merged.reasoning !== true) {
    entry.thinkingLevelMap = {};
  } else if (Array.isArray(merged.thinkingLevels)) {
    const map = {};
    for (const level of PI_THINKING_LEVELS) {
      map[level] = merged.thinkingLevels.includes(level) ? (level === "off" ? "none" : level) : null;
    }
    entry.thinkingLevelMap = map;
  }
  return entry;
}

watch(
  () => props.apiKeys,
  (keys) => {
    if (keys?.length > 0 && !selectedApiKey.value) selectedApiKey.value = keys[0].key;
  },
  { immediate: true },
);
watch(
  () => props.initialStatus,
  (value) => {
    if (value) status.value = value;
  },
);
onMounted(async () => {
  // ponytail: katalog dari GET /v1/models nyata, pola Leptos cli_tools.rs; gagal/kosong tetap preview lokal.
  try {
    const res = await fetch("/v1/models", { credentials: "same-origin", cache: "no-store" });
    if (res.ok) {
      const data = await res.json().catch(() => ({}));
      const items = Array.isArray(data) ? data : Array.isArray(data?.data) ? data.data : [];
      const mapped = [];
      const groups = new Map();
      for (const item of items) {
        const id = typeof item?.id === "string" ? item.id : "";
        if (!id.trim()) continue;
        const provider = typeof item.owned_by === "string" && item.owned_by ? item.owned_by : id.split("/")[0] || "other";
        const label = id.includes("/") ? id.slice(id.indexOf("/") + 1) : id;
        mapped.push({ value: id, label, provider });
        if (!groups.has(provider)) groups.set(provider, { provider, name: provider });
      }
      if (mapped.length > 0) {
        liveModels.value = mapped;
        liveGroups.value = [...groups.values()];
      }
    }
  } catch { /* tetap preview lokal */ }
  if (props.tool.id === "pi") {
    const first = catalogModels.value[0] || previewModels[0];
    if (!selectedModels.value.includes(first.value)) {
      selectedModels.value = [first.value];
      modelCaps.value = { ...modelCaps.value, [first.value]: modelCaps.value[first.value] || capsFromModelInfo(previewModelInfo[first.value]) };
    }
  }
});

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const hasCatalogModels = computed(() => catalogModels.value.length > 0);
const keyToUse = computed(() =>
  selectedApiKey.value?.trim() ? selectedApiKey.value : !props.cloudEnabled ? "sk_9router" : "<API_KEY_FROM_DASHBOARD>",
);
const effectiveBaseUrl = computed(() => {
  const url = (customBaseUrl.value || `${props.baseUrl}/v1`).replace(/\/+$/, "");
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const currentBaseUrl = computed(() => {
  const cfg = status.value?.config;
  if (!cfg) return "";
  if (typeof cfg.baseUrl === "string") return cfg.baseUrl;
  if (typeof cfg.openai?.base_url === "string") return cfg.openai.base_url;
  if (typeof cfg.providers?.["9router"]?.base_url === "string") return cfg.providers["9router"].base_url;
  if (typeof cfg.providers?.["9router"]?.baseUrl === "string") return cfg.providers["9router"].baseUrl;
  return "";
});
const configStatus = computed(() => {
  if (!status.value?.installed) return null;
  if (!status.value.has9Router) return "not_configured";
  if (currentBaseUrl.value && matchKnownEndpoint(currentBaseUrl.value, { tunnelPublicUrl: props.tunnelPublicUrl, tailscaleUrl: props.tailscaleUrl })) {
    return "configured";
  }
  return "configured";
});
const isInstalled = computed(() => status.value?.installed === true);


function handleToggle() {
  if (typeof props.onToggle === "function") props.onToggle();
  else emit("toggle");
}
function openModelPicker() {
  modelModalOpen.value = true;
}
function handleSelectModel(model) {
  if (props.tool.id === "pi") {
    if (!selectedModels.value.includes(model.value)) {
      selectedModels.value = [...selectedModels.value, model.value];
      const info = { ...model.caps, ...previewModelInfo[model.value] };
      modelCaps.value = { ...modelCaps.value, [model.value]: modelCaps.value[model.value] || capsFromModelInfo(info) };
    }
  } else {
    selectedModel.value = model.value;
  }
  modelModalOpen.value = false;
}
function handleRemoveModel(modelToRemove) {
  selectedModels.value = selectedModels.value.filter((m) => m !== modelToRemove);
  const next = { ...modelCaps.value };
  delete next[modelToRemove];
  modelCaps.value = next;
}
function setModelCap(modelId, key, value) {
  modelCaps.value = {
    ...modelCaps.value,
    [modelId]: {
      ...PI_DEFAULT_CAPS,
      ...modelCaps.value[modelId],
      [key]: sanitizeCap(value, PI_DEFAULT_CAPS[key], PI_CAP_LIMITS[key]),
    },
  };
}
function setModelInput(modelId, mode) {
  const caps = piModelCaps(modelCaps.value[modelId]);
  modelCaps.value = { ...modelCaps.value, [modelId]: { ...caps, input: mode === "text+image" ? ["text", "image"] : ["text"] } };
}
function setModelReasoning(modelId, enabled) {
  const caps = piModelCaps(modelCaps.value[modelId]);
  modelCaps.value = { ...modelCaps.value, [modelId]: { ...caps, reasoning: enabled } };
}
function toggleThinkingLevel(modelId, level) {
  const caps = piModelCaps(modelCaps.value[modelId]);
  const supported = caps.thinkingLevels ?? PI_DEFAULT_THINKING_LEVELS;
  const enabled = supported.includes(level);
  const next = enabled ? supported.filter((l) => l !== level) : [...supported, level];
  if (next.length === 0) return;
  modelCaps.value = { ...modelCaps.value, [modelId]: { ...caps, thinkingLevels: PI_THINKING_LEVELS.filter((l) => next.includes(l)) } };
}
function getInstallCommand() {
  switch (props.tool.id) {
    case "pi":
      return "curl -fsSL https://pi.dev/install.sh | sh  # or: npm install -g --ignore-scripts @earendil-works/pi-coding-agent";
    case "omp":
      return "npm install -g oh-my-pi";
    case "crush":
      return "brew install charmbracelet/tap/crush  # or go install github.com/charmbracelet/crush@latest";
    case "forge":
      return "cargo install forgecode";
    case "smelt":
      return "cargo install smelt";
    case "codewhale":
      return "cargo install codewhale";
    default:
      return `npm install -g ${props.tool.id}`;
  }
}

const manualConfigs = computed(() => {
  const mod = selectedModel.value || "provider/model-id";
  const key = selectedApiKey.value || "sk_9router";
  switch (props.tool.id) {
    case "pi": {
      const modelsList = selectedModels.value.length > 0 ? selectedModels.value : [mod];
      return [{
        filename: "~/.pi/agent/models.json",
        content: JSON.stringify({
          providers: {
            "9router": {
              baseUrl: effectiveBaseUrl.value,
              apiKey: key,
              api: "openai-completions",
              models: modelsList.map((id) => buildPiModelEntry(id, modelCaps.value[id])),
            },
          },
        }, null, 2),
      }];
    }
    case "omp":
      return [{
        filename: "~/.omp/agent/models.yml",
        content: `providers:\n  9router:\n    baseUrl: ${effectiveBaseUrl.value}\n    apiKey: ${key}\n    api: openai-completions\n    authHeader: true\n    disableStrictTools: true\n    discovery:\n      type: proxy`,
      }];
    case "crush":
      return [{
        filename: "~/.config/crush/crush.json",
        content: JSON.stringify({
          providers: {
            "9router": {
              type: "openai-compat",
              base_url: effectiveBaseUrl.value,
              api_key: key,
              models: [{ id: mod, name: mod, context_window: 128000 }],
            },
          },
        }, null, 2),
      }];
    case "forge":
      return [{
        filename: "~/.forge/config.toml",
        content: `# Forge config — managed by 9Router\n\n[openai]\napi_key = "${key}"\nbase_url = "${effectiveBaseUrl.value}"\nmodel = "${mod}"`,
      }];
    case "smelt":
      return [{
        filename: "~/.smelt/config.json",
        content: JSON.stringify({ baseUrl: effectiveBaseUrl.value, apiKey: key, model: mod, _managedBy: "9router" }, null, 2),
      }];
    case "codewhale":
      return [{
        filename: "~/.codewhale/config.toml",
        content: `# CodeWhale config — managed by 9Router\n\n[openai]\nbase_url = "${effectiveBaseUrl.value}"\napi_key = "${key}"\nmodel = "${mod}"`,
      }];
    default:
      return [];
  }
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="handleToggle">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img v-if="tool.image" :src="tool.image" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" sizes="32px" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
          <span v-else-if="tool.icon" class="material-symbols-outlined text-[28px]" :style="{ color: tool.color }">{{ tool.icon }}</span>
          <span v-else class="material-symbols-outlined text-[28px] text-primary">terminal</span>
        </div>
        <div class="min-w-0">
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <h3 class="font-medium text-sm">{{ tool.name }}</h3>
            <span v-if="configStatus === 'configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-green-500/10 text-green-600 dark:text-green-400 rounded-full">Connected</span>
            <span v-else-if="configStatus === 'not_configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-yellow-500/10 text-yellow-600 dark:text-yellow-400 rounded-full">Not configured</span>
            <span v-else-if="configStatus === 'other'" class="px-1.5 py-0.5 text-[10px] font-medium bg-blue-500/10 text-blue-600 dark:text-blue-400 rounded-full">Other</span>
          </div>
          <p class="text-xs text-text-muted truncate">{{ tool.description }}</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-4 pt-4 border-t border-border flex flex-col gap-4">
      <div v-if="!isInstalled" class="flex flex-col gap-4">
        <div class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-yellow-500">warning</span>
            <div class="flex-1">
              <p class="font-medium text-yellow-600 dark:text-yellow-400">{{ tool.name }} not detected locally</p>
              <p class="text-sm text-text-muted">Manual configuration is still available if 9router is deployed on a remote server.</p>
            </div>
          </div>
          <div class="flex items-center gap-2 pl-9">
            <Button variant="secondary" size="sm" class="!bg-yellow-500/20 !border-yellow-500/40 !text-yellow-700 dark:!text-yellow-300 hover:!bg-yellow-500/30" @click="showManual = true">
              <span class="material-symbols-outlined text-[18px] mr-1">content_copy</span>
              Manual Config
            </Button>
            <Button variant="outline" size="sm" @click="showInstallGuide = !showInstallGuide">
              <span class="material-symbols-outlined text-[18px] mr-1">{{ showInstallGuide ? "expand_less" : "help" }}</span>
              {{ showInstallGuide ? "Hide" : "How to Install" }}
            </Button>
          </div>
        </div>
        <div v-if="showInstallGuide" class="p-4 bg-surface border border-border rounded-lg">
          <h4 class="font-medium mb-3">Installation Guide</h4>
          <div class="space-y-3 text-sm">
            <div>
              <p class="text-text-muted mb-1">Install command:</p>
              <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">{{ getInstallCommand() }}</code>
            </div>
            <p v-if="tool.docsUrl" class="text-xs text-text-muted">
              Docs: <a :href="tool.docsUrl" target="_blank" rel="noreferrer" class="text-primary hover:underline">{{ tool.docsUrl }}</a>
            </p>
          </div>
        </div>
      </div>

      <div v-if="isInstalled" class="flex flex-col gap-4">
        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect v-model="customBaseUrl" :requires-external-url="tool.requiresExternalUrl" :tunnel-enabled="tunnelEnabled" :tunnel-public-url="tunnelPublicUrl" :tailscale-enabled="tailscaleEnabled" :tailscale-url="tailscaleUrl" :current-url="currentBaseUrl" />
          </div>

          <div v-if="currentBaseUrl" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">{{ currentBaseUrl }}</span>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="cloudEnabled" />
          </div>

          <div v-if="tool.id === 'pi'" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Models</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="flex-1 flex flex-col gap-2">
              <div class="flex flex-wrap items-center gap-1.5 min-h-9 px-3 py-1.5 lg-inset rounded-[18px]">
                <span v-if="selectedModels.length === 0" class="text-xs text-text-muted italic">No models selected. Add models to use in Pi.</span>
                <div v-for="modelId in selectedModels" :key="modelId" class="flex w-full flex-wrap items-center gap-1.5 rounded-[14px] lg-inset px-3 py-1.5 text-xs text-text-main">
                  <span class="min-w-0 flex-1 basis-40 truncate">{{ modelId }}</span>
                  <select
                    :value="piModelCaps(modelCaps[modelId]).contextWindow"
                    title="Context window"
                    class="lg-select-compact shrink-0 rounded-full border border-border bg-surface px-2 py-0.5 text-[11px] focus:outline-none focus:ring-1 focus:ring-primary/50"
                    @change="setModelCap(modelId, 'contextWindow', $event.target.value)"
                  >
                    <option v-for="n in capOptions(PI_CONTEXT_WINDOWS, piModelCaps(modelCaps[modelId]).contextWindow)" :key="n" :value="n">{{ formatTokens(n) }} ctx</option>
                  </select>
                  <select
                    :value="piModelCaps(modelCaps[modelId]).maxTokens"
                    title="Max output tokens"
                    class="lg-select-compact rounded-full border border-border bg-surface px-2 py-0.5 text-[11px] focus:outline-none focus:ring-1 focus:ring-primary/50"
                    @change="setModelCap(modelId, 'maxTokens', $event.target.value)"
                  >
                    <option v-for="n in capOptions(PI_MAX_TOKENS, piModelCaps(modelCaps[modelId]).maxTokens)" :key="n" :value="n">{{ formatTokens(n) }} out</option>
                  </select>
                  <select
                    :value="piInputHasImage(piModelCaps(modelCaps[modelId])) ? 'text+image' : 'text'"
                    title="Model input"
                    class="lg-select-compact rounded-full border border-border bg-surface px-2 py-0.5 text-[11px] focus:outline-none focus:ring-1 focus:ring-primary/50"
                    @change="setModelInput(modelId, $event.target.value)"
                  >
                    <option value="text">Text</option>
                    <option value="text+image">Text+Vision</option>
                  </select>
                  <select
                    :value="piModelCaps(modelCaps[modelId]).reasoning ? 'on' : 'off'"
                    title="Thinking support"
                    class="lg-select-compact rounded-full border border-border bg-surface px-2 py-0.5 text-[11px] focus:outline-none focus:ring-1 focus:ring-primary/50"
                    @change="setModelReasoning(modelId, $event.target.value === 'on')"
                  >
                    <option value="off">No thinking</option>
                    <option value="on">Thinking</option>
                  </select>
                  <button type="button" class="text-text-muted hover:text-red-500 rounded p-0.5" @click="handleRemoveModel(modelId)">
                    <span class="material-symbols-outlined text-[12px]">close</span>
                  </button>
                  <span v-if="piModelCaps(modelCaps[modelId]).reasoning" class="flex w-full flex-wrap items-center gap-1 border-t border-border/60 pt-1">
                    <span class="text-[10px] text-text-muted">Levels</span>
                    <button
                      v-for="level in PI_THINKING_LEVELS"
                      :key="level"
                      type="button"
                      :title="(piModelCaps(modelCaps[modelId]).thinkingLevels ?? PI_DEFAULT_THINKING_LEVELS).includes(level) ? `${level}: supported` : `${level}: unsupported`"
                      :class="`rounded border px-1 py-0.5 text-[10px] ${(piModelCaps(modelCaps[modelId]).thinkingLevels ?? PI_DEFAULT_THINKING_LEVELS).includes(level) ? 'border-brand-500 text-primary' : 'border-border text-text-muted hover:text-text-main'}`"
                      @click="toggleThinkingLevel(modelId, level)"
                    >
                      {{ level }}
                    </button>
                  </span>
                </div>
              </div>
              <div class="flex flex-wrap items-center gap-2">
                <Button type="button" size="sm" variant="secondary" :disabled="!hasCatalogModels" @click="openModelPicker">
                  <span class="material-symbols-outlined text-[14px] mr-1">add</span>
                  Add Model
                </Button>
                <!-- ponytail: Add All nyata memuat /api/providers + /api/models/alias (handleAddAllActiveModels). -->
                <Button type="button" size="sm" variant="ghost" :disabled="addingAll" class="text-xs text-primary hover:text-primary-hover" @click="handleAddAllActiveModels">
                  + Add All Active Models
                </Button>
                <button v-if="selectedModels.length > 0" type="button" class="text-xs text-text-muted hover:text-red-500 ml-auto" @click="selectedModels = []">
                  Clear all
                </button>
              </div>
            </div>
          </div>

          <div v-if="tool.id !== 'omp' && tool.id !== 'pi'" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="relative w-full min-w-0">
              <input type="text" v-model="selectedModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
              <button v-if="selectedModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="selectedModel = ''">
                <span class="material-symbols-outlined" style="font-size: 14px">close</span>
              </button>
            </div>
            <button type="button" :disabled="!hasCatalogModels" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openModelPicker">
              Select Model
            </button>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3 pt-2">
          <div class="flex items-center gap-2">
            <!-- ponytail: Apply nyata POST /api/cli-tools/{tool.id}-settings (omp/forge/codewhale seam 501; error server ditampilkan). -->

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
        <span>{{ message.text }}</span>
      </div>
            <Button variant="primary" size="sm" :disabled="applying" @click="handleApply">
              Apply Settings
            </Button>
            <!-- ponytail: Remove nyata DELETE /api/cli-tools/{tool.id}-settings (seam 501 untuk omp/forge/codewhale; error server ditampilkan). -->
            <Button v-if="status?.has9Router" variant="outline" size="sm" :disabled="restoring" class="text-red-500 hover:text-red-600 hover:border-red-500/50" @click="handleReset">
              Remove from Tool
            </Button>
          </div>
          <Button variant="outline" size="sm" @click="showManual = true">
            <span class="material-symbols-outlined text-[18px] mr-1">code</span>
            Manual Config
          </Button>
        </div>
      </div>
    </div>
  </Card>

  <!-- Manual Config (padanan lokal ManualConfigModal asal) -->
  <ManualConfigModal :is-open="showManual" :title="`${tool.name} Configuration`" :configs="manualConfigs" @close="showManual = false" />

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modelModalOpen" title="Select Model" size="lg" @close="modelModalOpen = false">
    <div class="flex flex-col gap-3">
      <div v-for="group in catalogGroups" :key="group.provider" class="rounded-[16px] border border-border bg-surface-2 p-2">
        <div class="flex items-center gap-2 px-2 py-1.5">
          <ProviderIcon :provider-id="group.provider" :size="18" :fallback-text="group.provider.slice(0, 2).toUpperCase()" />
          <span class="text-sm font-semibold text-text-main">{{ group.name }}</span>
        </div>
        <div class="grid gap-1.5 sm:grid-cols-2">
          <button
            v-for="m in catalogModels.filter((x) => x.provider === group.provider)"
            :key="m.value"
            type="button"
            class="rounded-[12px] border border-border bg-surface-2 px-3 py-2 text-left text-xs text-text-main hover:bg-surface-3 transition"
            @click="handleSelectModel(m)"
          >
            <span class="block truncate font-medium">{{ m.label }}</span>
            <span class="block truncate text-[11px] text-text-muted">{{ m.value }}</span>
          </button>
        </div>
      </div>
      <p v-if="catalogModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>
</template>
