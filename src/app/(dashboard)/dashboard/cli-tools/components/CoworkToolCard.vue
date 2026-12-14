<!-- ponytail: port 1:1 dari 9router cli-tools/components/CoworkToolCard.js. Status/Apply/Reset/Create-combo nyata ke /api/cli-tools/cowork-settings + POST /api/combos (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, onMounted, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
import Input from "@/shared/components/Input.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import BaseUrlSelect from "./BaseUrlSelect.vue";
import ApiKeySelect from "./ApiKeySelect.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "anthropic", name: "Anthropic" },
  { provider: "openai", name: "OpenAI (Codex)" },
  { provider: "gemini", name: "Gemini" },
  { provider: "opencode", name: "OpenCode Zen" },
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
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
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCoworkStatus = {
  installed: true,
  has9Router: true,
  cowork: {
    baseUrl: "http://127.0.0.1:20128/v1",
    models: ["cc/claude-sonnet-4-5"],
    plugins: [{ name: "exa", title: "Exa", toolNames: ["web_search", "web_fetch"] }],
    localPlugins: [],
    customPlugins: [],
  },
  defaultPlugins: [
    { name: "exa", title: "Exa", toolNames: ["web_search", "web_fetch"] },
    { name: "mcp-server-github", title: "GitHub MCP", toolNames: ["search_code", "list_issues"] },
  ],
  localStdioPlugins: [
    { name: "browsermcp", extensionUrl: "https://chromewebstore.google.com/" },
  ],
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewPlugins = [
  {
    name: "exa",
    title: "Exa",
    description: "Web search and fetch tools for research agents.",
    url: "https://mcp.exa.ai/mcp",
    transport: "http",
    oauth: false,
    toolCount: 2,
    toolNames: ["web_search", "web_fetch"],
  },
  {
    name: "mcp-server-github",
    title: "GitHub MCP",
    description: "Repository, issue, and pull request tools for GitHub.",
    url: "https://api.githubcopilot.com/mcp/",
    transport: "http",
    oauth: false,
    toolCount: 3,
    toolNames: ["search_code", "list_issues", "create_pull_request"],
  },
  {
    name: "mcp-server-slack",
    title: "Slack MCP",
    description: "Channel list and messaging tools for Slack.",
    url: "https://slack.mcp.example.com/sse",
    transport: "sse",
    oauth: true,
    toolCount: 2,
    toolNames: ["list_channels", "post_message"],
  },
];

const stripSlashV1 = (url) => (url || "").replace(/\/+$/, "");
const stripV1Suffix = (url) => (url || "").replace(/\/v1\/?$/, "");
const ensureV1 = (url) => {
  const trimmed = stripSlashV1(url);
  if (!trimmed) return "";
  return /\/v1$/.test(trimmed) ? trimmed : `${trimmed}/v1`;
};

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  hasActiveProviders: { type: Boolean, default: false },
  cloudEnabled: { type: Boolean, default: false },
  cloudUrl: { type: String, default: "" },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
  initialStatus: { type: Object, default: null },
  modelMappings: { type: Object, default: () => ({}) },
});

defineEmits(["toggle", "modelMappingChange"]);

const status = computed(() => liveStatus.value || props.initialStatus || previewCoworkStatus);

const liveStatus = ref(null);
const applying = ref(false);
const restoring = ref(false);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/cowork-settings", { credentials: "same-origin" });
    if (res.ok) liveStatus.value = await res.json().catch(() => null);
  } catch { /* preview lokal */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  if (selectedModels.value.length === 0) { message.value = { type: "error", text: "Please select at least one model" }; return; }
  applying.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/cowork-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: getEffectiveBaseUrl.value, apiKey: keyToUse.value, models: selectedModels.value, plugins: plugins.value, localPlugins: localPlugins.value, customPlugins: customPlugins.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings applied!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to apply settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings" }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/cowork-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
async function handleCreateCombo() {
  const name = comboFullName.value;
  const models = comboModels.value && comboModels.value.length ? comboModels.value : selectedModels.value;
  try {
    const res = await fetch("/api/combos", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, models }),
    });
    const err = await res.json().catch(() => ({}));
    if (!res.ok) { message.value = { type: "error", text: err.error || "Failed to create combo" }; return; }
    if (!selectedModels.value.includes(name)) selectedModels.value = [...selectedModels.value, name];
    comboModalOpen.value = false;
    message.value = { type: "success", text: `Combo "${name}" created and added.` };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to create combo" }; }
}
const checking = ref(false);
const message = ref(null);
const selectedApiKey = ref("");
const selectedModels = ref([]);
const showManualConfigModal = ref(false);
const customBaseUrl = ref("");
const plugins = ref([]);
const localPlugins = ref(localPluginsSeed());
const customPlugins = ref([]);
const modelAliases = ref({});
const comboModalOpen = ref(false);
const modelSelectOpen = ref(false);
const marketplaceOpen = ref(false);
const addMcpOpen = ref(false);
const addMcpForm = ref({ name: "", url: "" });
const comboName = ref("");
const comboModels = ref([]);
const comboEditingIndex = ref(null);
const comboDraft = ref("");
const marketplaceSearch = ref("");
const marketplaceFilter = ref("all");
const marketplaceExpandedUrl = ref(null);
const marketplaceToolSelection = ref({});
const { copy } = useCopyToClipboard();

function localPluginsSeed() {
  return Array.isArray(statusCowork().localPlugins) ? [...statusCowork().localPlugins] : [];
}
function statusCowork() {
  return props.initialStatus?.cowork || previewCoworkStatus.cowork;
}
function pluginsSeed() {
  const cowork = statusCowork();
  const source = Array.isArray(cowork.plugins) && cowork.plugins.length > 0
    ? cowork.plugins
    : (status.value?.defaultPlugins || []);
  return Array.isArray(source) ? source.map((plugin) => ({ ...plugin })) : [];
}

selectedModels.value = Array.isArray(statusCowork().models) ? [...statusCowork().models] : [];
customBaseUrl.value = statusCowork().baseUrl ? stripV1Suffix(statusCowork().baseUrl) : "";
plugins.value = pluginsSeed();
selectedApiKey.value = props.apiKeys?.[0]?.key ?? previewApiKeys[0].key;

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim()
    ? selectedApiKey.value
    : !props.cloudEnabled
      ? "sk_9router"
      : "<API_KEY_FROM_DASHBOARD>",
);
const getEffectiveBaseUrl = computed(() => ensureV1(customBaseUrl.value || props.baseUrl));
const currentBaseUrl = computed(() => statusCowork().baseUrl || "");
const configStatus = computed(() => {
  if (!status.value?.installed) return null;
  if (!statusCowork().baseUrl) return "not_configured";
  return status.value.has9Router ? "configured" : "other";
});
const hasProvidersForPicker = computed(
  () => props.hasActiveProviders || (props.activeProviders?.length > 0) || previewProviders.length > 0,
);
const exaEnabled = computed(() => plugins.value.some((plugin) => plugin.name === "exa"));
const exaDef = computed(() => (status.value?.defaultPlugins || []).find((plugin) => plugin.name === "exa"));
const browserDef = computed(
  () => (status.value?.localStdioPlugins || []).find((plugin) => plugin.name === "browsermcp") || null,
);
const browserEnabled = computed(() => localPlugins.value.includes("browsermcp"));
const otherLocalPlugins = computed(
  () => (status.value?.localStdioPlugins || []).filter((plugin) => plugin.name !== "browsermcp"),
);

const modelGroups = computed(() =>
  previewProviders.map((provider) => ({
    ...provider,
    models: previewModels.filter((model) => model.provider === provider.provider),
  })),
);
const visiblePlugins = computed(() => plugins.value.filter((plugin) => plugin.name !== "exa"));
const comboFullName = computed(() => `claude-${comboName.value.trim()}`);
const comboNameError = computed(() => {
  if (!comboName.value.trim()) return "";
  return /^[a-zA-Z0-9_.\-]+$/.test(comboFullName.value)
    ? ""
    : "Only letters, numbers, -, _ and . allowed";
});
const marketplaceFiltered = computed(() => {
  const query = marketplaceSearch.value.trim().toLowerCase();
  return previewPlugins.filter((plugin) => {
    if (marketplaceFilter.value === "authless" && plugin.oauth) return false;
    if (marketplaceFilter.value === "oauth" && !plugin.oauth) return false;
    if (!query) return true;
    return [plugin.title, plugin.description, plugin.name]
      .filter(Boolean)
      .some((value) => value.toLowerCase().includes(query));
  });
});
const addedPluginNames = computed(() => new Set(plugins.value.map((plugin) => plugin.name)));


function handleRemoveModel(model) {
  selectedModels.value = selectedModels.value.filter((item) => item !== model);
}
function handleAddModel(model) {
  const value = model?.value || model?.name || model;
  if (!value || selectedModels.value.includes(value)) return;
  selectedModels.value = [...selectedModels.value, value];
}
function pickPreviewModel(model) {
  handleAddModel(model);
}
function openComboModal() {
  comboName.value = "";
  comboModels.value = [];
  comboEditingIndex.value = null;
  comboDraft.value = "";
  comboModalOpen.value = true;
}
function selectComboModel(model) {
  const value = model?.value || model?.name || model;
  if (!value || comboModels.value.includes(value)) return;
  comboModels.value = [...comboModels.value, value];
}
function removeComboModel(index) {
  comboModels.value = comboModels.value.filter((_, current) => current !== index);
  if (comboEditingIndex.value === index) comboEditingIndex.value = null;
}
function moveComboModel(index, direction) {
  const target = index + direction;
  if (target < 0 || target >= comboModels.value.length) return;
  const next = [...comboModels.value];
  [next[index], next[target]] = [next[target], next[index]];
  comboModels.value = next;
}
function startComboEdit(index) {
  comboEditingIndex.value = index;
  comboDraft.value = comboModels.value[index] || "";
}
function commitComboEdit(index) {
  const value = comboDraft.value.trim();
  if (value) {
    const next = [...comboModels.value];
    next[index] = value;
    comboModels.value = next;
  }
  comboEditingIndex.value = null;
}
function cancelComboEdit() {
  comboEditingIndex.value = null;
}
function handleComboNameInput(event) {
  let value = event.target.value;
  if (value.startsWith("claude-")) value = value.slice("claude-".length);
  comboName.value = value;
}
function submitLocalCombo() {
  const name = comboFullName.value;
  if (!name || comboNameError.value) return;
  handleAddModel({ value: name });
  comboModalOpen.value = false;
}
function expandMarketplacePlugin(plugin) {
  if (addedPluginNames.value.has(plugin.name)) return;
  if (marketplaceExpandedUrl.value === plugin.url) {
    marketplaceExpandedUrl.value = null;
    return;
  }
  marketplaceExpandedUrl.value = plugin.url;
  if (!marketplaceToolSelection.value[plugin.url]) {
    marketplaceToolSelection.value = {
      ...marketplaceToolSelection.value,
      [plugin.url]: Object.fromEntries((plugin.toolNames || []).map((toolName) => [toolName, true])),
    };
  }
}
function toggleMarketplaceTool(url, toolName) {
  marketplaceToolSelection.value = {
    ...marketplaceToolSelection.value,
    [url]: {
      ...(marketplaceToolSelection.value[url] || {}),
      [toolName]: !marketplaceToolSelection.value[url]?.[toolName],
    },
  };
}
function setAllMarketplaceTools(url, enabled) {
  const current = marketplaceToolSelection.value[url] || {};
  marketplaceToolSelection.value = {
    ...marketplaceToolSelection.value,
    [url]: Object.fromEntries(Object.keys(current).map((toolName) => [toolName, enabled])),
  };
}
function confirmMarketplaceAdd(plugin) {
  const selection = marketplaceToolSelection.value[plugin.url] || {};
  addPlugin({
    name: plugin.name,
    title: plugin.title,
    description: plugin.description,
    url: plugin.url,
    transport: plugin.transport,
    oauth: plugin.oauth,
    toolNames: Object.keys(selection).filter((toolName) => selection[toolName]),
  });
  marketplaceExpandedUrl.value = null;
}
function addPlugin(plugin) {
  if (plugins.value.some((current) => current.name === plugin.name)) return;
  plugins.value = [...plugins.value, plugin];
}
function removePlugin(name) {
  plugins.value = plugins.value.filter((plugin) => plugin.name !== name);
}
function setExaEnabled(enabled) {
  if (enabled && exaDef.value) {
    plugins.value = [...plugins.value.filter((plugin) => plugin.name !== "exa"), exaDef.value];
  } else {
    plugins.value = plugins.value.filter((plugin) => plugin.name !== "exa");
  }
}
function setBrowserEnabled(enabled) {
  localPlugins.value = enabled
    ? [...localPlugins.value, "browsermcp"]
    : localPlugins.value.filter((name) => name !== "browsermcp");
}
function setLocalPluginEnabled(name, enabled) {
  localPlugins.value = enabled
    ? [...localPlugins.value, name]
    : localPlugins.value.filter((current) => current !== name);
}
function openAddMcp() {
  addMcpForm.value = { name: "", url: "" };
  addMcpOpen.value = true;
}
function submitAddMcp() {
  const name = addMcpForm.value.name.trim().replace(/\s+/g, "-").toLowerCase();
  const url = addMcpForm.value.url.trim();
  if (!name || !url) return;
  customPlugins.value = [
    ...customPlugins.value.filter((plugin) => plugin.name !== name),
    { name, url, transport: "sse", custom: true },
  ];
  addMcpOpen.value = false;
}

const manualConfigs = computed(() => {
  const modelsToShow = selectedModels.value.length > 0 ? selectedModels.value : ["provider/model-id"];
  const config = {
    inferenceProvider: "gateway",
    inferenceGatewayBaseUrl: getEffectiveBaseUrl.value || "https://your-public-host/v1",
    inferenceGatewayApiKey: keyToUse.value,
    inferenceModels: modelsToShow.map((name) => ({ name })),
  };
  return [{
    filename: "~/Library/Application Support/Claude-3p/configLibrary/<appliedId>.json",
    content: JSON.stringify(config, null, 2),
  }];
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="$emit('toggle')">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img v-if="tool.image" :src="tool.image" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
          <span v-else-if="tool.icon" class="material-symbols-outlined text-xl" :style="{ color: tool.color }">{{ tool.icon }}</span>
        </div>
        <div class="min-w-0">
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <h3 class="font-medium text-sm">{{ tool.name }}</h3>
            <span v-if="configStatus === 'configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-green-500/10 text-green-700 dark:text-green-400 rounded-full">Connected</span>
            <span v-else-if="configStatus === 'not_configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-yellow-500/10 text-yellow-700 dark:text-yellow-400 rounded-full">Not configured</span>
            <span v-else-if="configStatus === 'other'" class="px-1.5 py-0.5 text-[10px] font-medium bg-blue-500/10 text-blue-600 dark:text-blue-400 rounded-full">Other</span>
          </div>
          <p class="text-xs text-text-muted truncate">{{ tool.description }}</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-4 pt-4 border-t border-border flex flex-col gap-4">
      <div v-if="checking" class="flex items-center gap-2 text-text-muted">
        <span class="material-symbols-outlined animate-spin">progress_activity</span>
        <span>Checking Claude Cowork...</span>
      </div>

      <div v-if="!checking && status && !status.installed" class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
        <div class="flex items-start gap-3">
          <span class="material-symbols-outlined text-yellow-500">warning</span>
          <div class="flex-1">
            <p class="font-medium text-yellow-700 dark:text-yellow-400">Claude Desktop (Cowork mode) not detected</p>
            <p class="text-sm text-text-muted">Open Claude Desktop → Help → Troubleshooting → Enable Developer mode → Configure third-party inference, then return here.</p>
          </div>
        </div>
        <div class="pl-9">
          <Button variant="secondary" size="sm" class="!bg-yellow-500/20 !border-yellow-500/40 !text-yellow-700 dark:!text-yellow-300 hover:!bg-yellow-500/30" @click="showManualConfigModal = true">
            <span class="material-symbols-outlined text-[18px] mr-1">content_copy</span>
            Manual Config
          </Button>
        </div>
      </div>

      <template v-if="!checking && status?.installed">
        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect
              :value="getEffectiveBaseUrl"
              :tunnel-enabled="props.tunnelEnabled"
              :tunnel-public-url="props.tunnelPublicUrl"
              :tailscale-enabled="props.tailscaleEnabled"
              :tailscale-url="props.tailscaleUrl"
              :cloud-enabled="props.cloudEnabled"
              :cloud-url="props.cloudUrl"
              :current-url="currentBaseUrl"
              @update:value="(url) => { customBaseUrl = stripV1Suffix(url); }"
            />
          </div>

          <div v-if="status?.cowork?.baseUrl" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">
              {{ status.cowork.baseUrl }}
            </span>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="props.cloudEnabled" />
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Models</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="flex-1 flex items-center gap-2">
              <div class="flex-1 flex flex-wrap items-center gap-1.5 min-h-9 px-3 py-1.5 lg-inset rounded-[18px]">
                <span v-if="selectedModels.length === 0" class="text-xs text-text-muted">No models selected</span>
                <span v-for="modelValue in selectedModels" :key="modelValue" class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-black/5 dark:bg-white/5 text-text-muted border border-transparent hover:border-border">
                  {{ modelValue }}
                  <button type="button" class="ml-0.5 hover:text-red-500" @click="handleRemoveModel(modelValue)">
                    <span class="material-symbols-outlined text-[12px]">close</span>
                  </button>
                </span>
                <button type="button" class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-black/5 dark:bg-white/5 text-text-muted border border-transparent hover:border-border" @click="modelSelectOpen = true">
                  <span class="material-symbols-outlined text-[12px]">add</span>
                  Add Model
                </button>
              </div>
              <button type="button" :disabled="!hasProvidersForPicker" :class="hasProvidersForPicker ? 'bg-primary/10 border-primary/40 text-primary hover:bg-primary/20 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'" class="shrink-0 px-2 py-1.5 rounded border text-xs whitespace-nowrap transition-colors" @click="openComboModal">+ Combo</button>
            </div>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
            <span class="w-32 shrink-0 text-sm font-semibold text-text-main text-right pt-2">MCP</span>
            <span class="material-symbols-outlined text-text-muted text-[14px] mt-2">arrow_forward</span>
            <div class="flex-1 flex flex-col gap-1">
              <div v-for="plugin in visiblePlugins" :key="plugin.name" class="flex items-center gap-2 px-2 py-1 bg-surface rounded border border-border">
                <span class="text-xs font-medium min-w-0 truncate flex-shrink-0">{{ plugin.title || plugin.name }}</span>
                <span v-if="plugin.oauth" class="text-[8px] text-amber-700 shrink-0">OAuth</span>
                <div class="flex-1 flex flex-wrap gap-1 overflow-hidden" style="max-height: 1.5rem">
                  <span v-for="toolName in (plugin.toolNames || []).slice(0, 6)" :key="toolName" class="text-[9px] px-1 py-0.5 rounded bg-black/5 dark:bg-white/5 text-text-muted whitespace-nowrap">{{ toolName }}</span>
                  <span v-if="(plugin.toolNames || []).length > 6" class="text-[9px] px-1 py-0.5 rounded bg-black/5 dark:bg-white/5 text-text-muted whitespace-nowrap">+{{ plugin.toolNames.length - 6 }}</span>
                </div>
                <button type="button" class="shrink-0 hover:text-red-500 ml-auto" @click="removePlugin(plugin.name)">
                  <span class="material-symbols-outlined text-[12px]">close</span>
                </button>
              </div>
              <div v-for="plugin in customPlugins" :key="plugin.name" class="flex items-center gap-2 px-2 py-1 bg-surface rounded border border-border">
                <span class="text-xs font-medium min-w-0 truncate flex-shrink-0">{{ plugin.name }}</span>
                <span class="text-[8px] px-1 py-0.5 rounded bg-blue-500/10 text-blue-500 shrink-0">custom</span>
                <span class="flex-1 text-[9px] text-text-muted truncate">{{ plugin.url }}</span>
                <button type="button" class="shrink-0 hover:text-red-500 ml-auto" @click="customPlugins = customPlugins.filter((current) => current.name !== plugin.name)">
                  <span class="material-symbols-outlined text-[12px]">close</span>
                </button>
              </div>
              <div v-if="visiblePlugins.length === 0 && customPlugins.length === 0" class="h-9 rounded-full px-3 text-xs text-text-muted lg-inset">No MCPs added</div>
              <div class="flex items-center gap-2 mt-0.5">
                <button type="button" class="h-9 rounded-full px-3 border text-xs bg-primary/10 border-primary/40 text-primary hover:bg-primary/20 cursor-pointer whitespace-nowrap" @click="marketplaceOpen = true">+ Browse</button>
                <button type="button" class="h-9 rounded-full px-3 border text-xs lg-inset text-text-muted hover:border-primary hover:text-primary cursor-pointer whitespace-nowrap" @click="openAddMcp">+ Custom</button>
                <a href="https://mcp.so" target="_blank" rel="noopener noreferrer" class="text-[10px] text-text-muted hover:text-primary underline ml-auto">Find MCPs →</a>
              </div>
            </div>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
            <span class="w-32 shrink-0 text-sm font-semibold text-text-main text-right pt-1">Tools</span>
            <span class="material-symbols-outlined text-text-muted text-[14px] mt-1.5">arrow_forward</span>
            <div class="flex-1 flex flex-col gap-1.5">
              <label class="flex items-start gap-2 cursor-pointer px-2 py-1.5 bg-surface rounded border border-border">
                <input type="checkbox" :checked="exaEnabled" class="mt-0.5" @change="setExaEnabled($event.target.checked)" />
                <div class="flex-1 min-w-0">
                  <div class="text-xs font-medium">Web Search &amp; Fetch (Exa)</div>
                  <p class="text-[10px] text-text-muted leading-snug">Replaces built-in WebSearch/WebFetch. Auto-strips duplicates from tool list.</p>
                </div>
              </label>
              <label v-if="browserDef" class="flex items-start gap-2 cursor-pointer px-2 py-1.5 bg-surface rounded border border-border">
                <input type="checkbox" :checked="browserEnabled" class="mt-0.5" @change="setBrowserEnabled($event.target.checked)" />
                <div class="flex-1 min-w-0">
                  <div class="text-xs font-medium">Browser Control (Browser MCP)</div>
                  <p class="text-[10px] text-text-muted leading-snug">
                    Controls your running Chrome. Auto-strips Cowork's built-in browser tools.
                    <a :href="browserDef.extensionUrl" target="_blank" rel="noopener noreferrer" class="text-primary underline">Install Chrome extension</a>
                  </p>
                </div>
              </label>
            </div>
          </div>

          <div v-if="otherLocalPlugins.length > 0" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
            <span class="w-32 shrink-0 text-sm font-semibold text-text-main text-right pt-1">Local Plugins</span>
            <span class="material-symbols-outlined text-text-muted text-[14px] mt-1.5">arrow_forward</span>
            <div class="flex-1 flex flex-col gap-2">
              <div class="flex flex-col gap-1.5 px-2 py-1.5 bg-surface rounded border border-border">
                <label v-for="plugin in otherLocalPlugins" :key="plugin.name" class="flex items-start gap-2 cursor-pointer">
                  <input type="checkbox" :checked="localPlugins.includes(plugin.name)" class="mt-0.5" @change="setLocalPluginEnabled(plugin.name, $event.target.checked)" />
                  <div class="flex-1 min-w-0">
                    <div class="flex flex-wrap items-center gap-1.5">
                      <span class="text-xs font-medium">{{ plugin.title }}</span>
                      <span class="text-[8px] text-amber-700">stdio</span>
                    </div>
                    <p class="text-[10px] text-text-muted leading-snug">{{ plugin.description }}</p>
                    <a v-if="plugin.extensionUrl" :href="plugin.extensionUrl" target="_blank" rel="noopener noreferrer" class="text-[10px] text-primary underline">Install Chrome extension</a>
                  </div>
                </label>
              </div>
              <p class="text-[10px] text-text-muted leading-snug">
                ⚠️ Local plugins run as subprocess via <code class="px-1 py-0.5 rounded bg-black/5 dark:bg-white/5">npx</code>. Requires Node.js installed.
              </p>
            </div>
          </div>
        </div>

        <div v-if="message" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-700' : 'bg-red-500/10 text-red-600'}`">
          <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
          <span>{{ message.text }}</span>
        </div>

        <div class="flex flex-col sm:flex-row sm:items-center gap-2">
          <!-- ponytail: Apply/Reset nyata memanggil API settings (handler handleApply/handleReset); error server ditampilkan via message. -->
          <Button variant="primary" size="md" :disabled="selectedModels.length === 0" class="w-full sm:w-auto" @click="handleApply">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply
          </Button>
          <Button variant="secondary" size="md" :disabled="!status.has9Router" class="w-full sm:w-auto" @click="handleReset">
            <span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" class="w-full sm:w-auto" @click="showManualConfigModal = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>
      </template>
    </div>
  </Card>

  <ManualConfigModal :is-open="showManualConfigModal" title="Claude Cowork - Manual Configuration" :configs="manualConfigs" @close="showManualConfigModal = false" />

  <!-- ponytail: ComboFormModal shared (src/shared/components/ComboFormModal.vue) tidak dipakai langsung di batch integrasi ini (di luar daftar wiring shared cli-tools); modal combo lokal dipertahankan setara asal CoworkToolCard.js dengan penyimpanan combo diganti state lokal tanpa API. -->
  <Modal :is-open="comboModalOpen" title="Create Cowork Combo" size="lg" @close="comboModalOpen = false">
    <div class="flex flex-col gap-3">
      <div>
        <label class="text-sm font-medium mb-1 block" for="cowork-combo-name">Combo Name</label>
        <div class="flex items-stretch">
          <span class="inline-flex items-center px-2 rounded-l border border-r-0 border-black/10 dark:border-white/10 bg-black/[0.04] dark:bg-white/[0.04] text-text-muted font-mono text-sm">claude-</span>
          <input
            id="cowork-combo-name"
            :value="comboName"
            type="text"
            placeholder="my-combo"
            class="flex-1 min-w-0 rounded-r border border-black/10 dark:border-white/10 bg-white dark:bg-black/20 px-2 py-1.5 font-mono text-sm outline-none focus:border-primary"
            @input="handleComboNameInput"
          />
        </div>
        <p v-if="comboNameError" class="text-[11px] text-red-500 mt-0.5">{{ comboNameError }}</p>
        <p class="text-[10px] text-text-muted mt-0.5">Auto-prefixed with "claude-". Only letters, numbers, -, _ and . allowed</p>
      </div>

      <div>
        <label class="text-sm font-medium mb-1.5 block">Models</label>
        <div v-if="comboModels.length === 0" class="text-center py-4 border border-dashed border-black/10 dark:border-white/10 rounded-lg bg-black/[0.01] dark:bg-white/[0.01]">
          <span class="material-symbols-outlined text-text-muted text-xl mb-1">layers</span>
          <p class="text-xs text-text-muted">No models added yet</p>
        </div>
        <div v-else class="flex max-h-[55vh] min-w-0 flex-col gap-1 overflow-y-auto sm:max-h-[350px]">
          <div
            v-for="(modelValue, index) in comboModels"
            :key="`${modelValue}-${index}`"
            class="group flex min-w-0 items-center gap-1.5 rounded-md bg-black/[0.02] px-2 py-1 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]"
          >
            <span class="text-[10px] font-medium text-text-muted w-3 text-center shrink-0">{{ index + 1 }}</span>
            <input
              v-if="comboEditingIndex === index"
              v-model="comboDraft"
              type="text"
              class="min-w-0 flex-1 rounded border border-brand-500/40 bg-white px-1.5 py-0.5 font-mono text-xs text-text-main outline-none dark:bg-black/20"
              @blur="commitComboEdit(index)"
              @keydown.enter="commitComboEdit(index)"
              @keydown.esc="cancelComboEdit"
            />
            <div
              v-else
              class="min-w-0 flex-1 cursor-text truncate rounded px-1.5 py-0.5 font-mono text-xs text-text-main hover:bg-black/5 dark:hover:bg-white/5"
              title="Click to edit"
              @click="startComboEdit(index)"
            >{{ modelValue }}</div>
            <div class="flex shrink-0 items-center gap-0.5">
              <button type="button" :disabled="index === 0" :class="index === 0 ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5'" class="p-0.5 rounded" title="Move up" @click="moveComboModel(index, -1)">
                <span class="material-symbols-outlined text-[12px]">arrow_upward</span>
              </button>
              <button type="button" :disabled="index === comboModels.length - 1" :class="index === comboModels.length - 1 ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5'" class="p-0.5 rounded" title="Move down" @click="moveComboModel(index, 1)">
                <span class="material-symbols-outlined text-[12px]">arrow_downward</span>
              </button>
            </div>
            <button type="button" class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 transition-all" title="Remove" @click="removeComboModel(index)">
              <span class="material-symbols-outlined text-[12px]">close</span>
            </button>
          </div>
        </div>
        <div class="flex flex-col gap-3 mt-2">
          <div v-for="group in modelGroups" :key="group.provider" class="rounded-[16px] border border-border bg-surface-2 p-2">
            <div class="flex items-center gap-2 px-2 py-1.5">
              <ProviderIcon :provider-id="group.provider" :size="18" :fallback-text="group.provider.slice(0, 2).toUpperCase()" />
              <span class="text-sm font-semibold text-text-main">{{ group.name }}</span>
            </div>
            <div class="grid gap-1.5 sm:grid-cols-2">
              <button
                v-for="model in group.models"
                :key="model.value"
                type="button"
                :class="`rounded-[12px] border px-3 py-2 text-left text-xs transition ${comboModels.includes(model.value) ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border bg-surface-2 text-text-main hover:bg-surface-3'}`"
                @click="selectComboModel(model)"
              >
                <span class="block truncate font-medium">{{ model.label }}</span>
                <span class="block truncate text-[11px] text-text-muted">{{ model.value }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      <div class="flex flex-col gap-2 pt-1 sm:flex-row">
        <Button variant="ghost" size="sm" full-width @click="comboModalOpen = false">Cancel</Button>
        <!-- ponytail: penyimpanan combo nyata POST /api/combos (handleCreateCombo); error server ditampilkan via message. -->
        <Button variant="primary" size="sm" full-width :disabled="!comboName.trim() || !!comboNameError" @click="handleCreateCombo">Create</Button>
        <Button variant="secondary" size="sm" full-width :disabled="!comboName.trim() || !!comboNameError" @click="submitLocalCombo">Add locally</Button>
      </div>
    </div>
  </Modal>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modelSelectOpen" title="Select Cowork Model" size="lg" @close="modelSelectOpen = false">
    <div class="flex flex-col gap-3">
      <div v-for="group in modelGroups" :key="group.provider" class="rounded-[16px] border border-border bg-surface-2 p-2">
        <div class="flex items-center gap-2 px-2 py-1.5">
          <ProviderIcon :provider-id="group.provider" :size="18" :fallback-text="group.provider.slice(0, 2).toUpperCase()" />
          <span class="text-sm font-semibold text-text-main">{{ group.name }}</span>
        </div>
        <div class="grid gap-1.5 sm:grid-cols-2">
          <button
            v-for="model in group.models"
            :key="model.value"
            type="button"
            :class="`rounded-[12px] border px-3 py-2 text-left text-xs transition ${selectedModels.includes(model.value) ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border bg-surface-2 text-text-main hover:bg-surface-3'}`"
            @click="pickPreviewModel(model)"
          >
            <span class="flex items-center gap-1">
              <span v-if="selectedModels.includes(model.value)" class="material-symbols-outlined text-[12px]">check</span>
              <span class="min-w-0 flex-1">
                <span class="block truncate font-medium">{{ model.label }}</span>
                <span class="block truncate text-[11px] text-text-muted">{{ model.value }}</span>
              </span>
            </span>
          </button>
        </div>
      </div>
      <p v-if="previewModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>

  <!-- ponytail: McpMarketplaceModal shared (src/shared/components/McpMarketplaceModal.vue) tidak dipakai langsung di batch integrasi ini (di luar daftar wiring shared cli-tools); marketplace lokal dipertahankan setara asal CoworkToolCard.js, probe tool asal tidak dipanggil dan daftar tool dari preview statis. -->
  <Modal :is-open="marketplaceOpen" title="Browse MCP Marketplace" size="lg" @close="marketplaceOpen = false">
    <div class="flex flex-col gap-3">
      <div class="flex items-center gap-2">
        <input
          v-model="marketplaceSearch"
          type="text"
          placeholder="Search by name or description..."
          class="flex-1 px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
        />
        <select
          v-model="marketplaceFilter"
          class="px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
        >
          <option value="all">All</option>
          <option value="authless">Authless</option>
          <option value="oauth">OAuth</option>
        </select>
      </div>

      <div class="flex flex-col gap-1 max-h-[60vh] overflow-y-auto">
        <div v-if="marketplaceFiltered.length === 0" class="text-center text-xs text-text-muted py-6">No servers match filter</div>
        <div v-for="plugin in marketplaceFiltered" :key="plugin.url" class="rounded border border-transparent hover:border-border">
          <div class="flex items-start gap-2 px-2 py-2 hover:bg-black/5 dark:hover:bg-white/5">
            <div class="size-7 rounded bg-surface shrink-0" />
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-1.5 flex-wrap">
                <span class="font-medium text-xs">{{ plugin.title }}</span>
                <span v-if="plugin.oauth" class="px-1 py-0.5 text-[9px] rounded bg-amber-500/10 text-amber-600">OAuth</span>
                <span v-else class="px-1 py-0.5 text-[9px] rounded bg-green-500/10 text-green-600">Authless</span>
                <span v-if="plugin.toolCount > 0" class="text-[10px] text-text-muted">{{ plugin.toolCount }} tools</span>
              </div>
              <p v-if="plugin.description" class="text-[10px] text-text-muted line-clamp-2 mt-0.5">{{ plugin.description }}</p>
            </div>
            <button
              type="button"
              :disabled="addedPluginNames.has(plugin.name)"
              :class="addedPluginNames.has(plugin.name)
                ? 'bg-green-500/10 text-green-600 cursor-default'
                : marketplaceExpandedUrl === plugin.url
                  ? 'bg-surface border border-border text-text-muted hover:bg-black/5'
                  : 'bg-brand-500/10 border border-brand-500/40 text-primary hover:bg-brand-500/20'"
              class="shrink-0 px-2 py-1 rounded text-[10px] font-medium transition-colors"
              @click="expandMarketplacePlugin(plugin)"
            >
              {{ addedPluginNames.has(plugin.name) ? "Added" : marketplaceExpandedUrl === plugin.url ? "Cancel" : "+ Add" }}
            </button>
          </div>
          <div v-if="marketplaceExpandedUrl === plugin.url" class="px-3 py-2 bg-surface/40 border-t border-border flex flex-col gap-2">
            <p v-if="plugin.oauth" class="text-[10px] text-amber-600 bg-amber-500/10 px-2 py-1 rounded">
              🔐 OAuth required. Add now and authenticate after Apply; tool list will be discovered after first connect.
            </p>
            <template v-if="(marketplaceToolSelection[plugin.url] || {}) && Object.keys(marketplaceToolSelection[plugin.url] || {}).length > 0">
              <div class="flex items-center justify-between">
                <span class="text-[10px] text-text-muted">
                  {{ Object.values(marketplaceToolSelection[plugin.url] || {}).filter(Boolean).length }}/{{ Object.keys(marketplaceToolSelection[plugin.url] || {}).length }} tools enabled
                </span>
                <div class="flex gap-1">
                  <button type="button" class="text-[10px] text-primary hover:underline" @click="setAllMarketplaceTools(plugin.url, true)">All</button>
                  <span class="text-[10px] text-text-muted">·</span>
                  <button type="button" class="text-[10px] text-primary hover:underline" @click="setAllMarketplaceTools(plugin.url, false)">None</button>
                </div>
              </div>
              <div class="grid grid-cols-2 gap-1 max-h-40 overflow-y-auto">
                <label v-for="toolName in Object.keys(marketplaceToolSelection[plugin.url] || {})" :key="toolName" class="flex items-center gap-1.5 text-[10px] cursor-pointer hover:bg-black/5 dark:hover:bg-white/5 px-1 rounded">
                  <input type="checkbox" :checked="!!marketplaceToolSelection[plugin.url]?.[toolName]" class="size-3" @change="toggleMarketplaceTool(plugin.url, toolName)" />
                  <span class="truncate">{{ toolName }}</span>
                </label>
              </div>
            </template>
            <p v-else class="text-[10px] text-text-muted">No tools advertised by server.</p>
            <button type="button" class="self-end px-2 py-1 rounded text-[10px] font-medium bg-[#e56a4a] text-white hover:bg-[#c24a2f]" @click="confirmMarketplaceAdd(plugin)">✓ Confirm Add</button>
          </div>
        </div>
      </div>

      <div class="text-[10px] text-text-muted text-right">
        {{ marketplaceFiltered.length }} of {{ previewPlugins.length }} servers
      </div>
    </div>
  </Modal>

  <Modal :is-open="addMcpOpen" title="Add Custom MCP" size="sm" @close="addMcpOpen = false">
    <div class="flex flex-col gap-4">
      <Input
        v-model="addMcpForm.name"
        label="Name"
        placeholder="my-mcp"
        @input="addMcpForm.name = $event.target.value.replace(/\s+/g, '-').toLowerCase()"
      />
      <Input v-model="addMcpForm.url" label="SSE URL" placeholder="https://your-mcp-server.com/sse" />
    </div>
    <template #footer>
      <Button variant="ghost" @click="addMcpOpen = false">Cancel</Button>
      <Button variant="primary" :disabled="!addMcpForm.name.trim() || !addMcpForm.url.trim()" @click="submitAddMcp">Add</Button>
    </template>
  </Modal>
</template>
