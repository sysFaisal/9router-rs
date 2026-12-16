<!-- ponytail: port 1:1 dari 9router cli-tools/components/CoworkToolCard.js. Status/Apply/Reset/Create-combo nyata ke /api/cli-tools/cowork-settings + POST /api/combos (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, onMounted, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
import ModelSelectModal from "@/shared/components/ModelSelectModal.vue";
import ComboFormModal from "@/shared/components/ComboFormModal.vue";
import McpMarketplaceModal from "@/shared/components/McpMarketplaceModal.vue";
import Input from "@/shared/components/Input.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import BaseUrlSelect from "./BaseUrlSelect.vue";
import ApiKeySelect from "./ApiKeySelect.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const stripSlashV1 = (url) => (url || "").replace(/\/+$/, "");
const stripV1Suffix = (url) => (url || "").replace(/\/v1\/?$/, "");
const ensureV1 = (url) => {
  const trimmed = stripSlashV1(url);
  if (!trimmed) return "";
  return /\/v1$/.test(trimmed) ? trimmed : `${trimmed}/v1`;
};

// ponytail: data hanya dari props parent (ToolDetailClient fetch katalog nyata);
// bentuk kosong dipertahankan agar rantai null-safe tanpa data karangan.
const catalogProviders = computed(() => props.catalogProviders || []);
const catalogApiKeys = [];
const emptyCoworkStatus = { installed: false, has9Router: false, cowork: {} };

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20228" },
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
  catalogProviders: { type: Array, default: () => [] },
  catalogModels: { type: Array, default: () => [] },
});

defineEmits(["toggle", "modelMappingChange"]);

const status = computed(() => liveStatus.value || props.initialStatus || emptyCoworkStatus);

const liveStatus = ref(null);
const applying = ref(false);
const restoring = ref(false);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/cowork-settings", { credentials: "same-origin" });
    if (res.ok) liveStatus.value = await res.json().catch(() => null);
  } catch { /* kosong sampai status nyata termuat */ }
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
// ComboFormModal mengirim { name, models }; combo name sudah ber-prefix claude-.
async function handleComboFormSave({ name, models }) {
  try {
    const res = await fetch("/api/combos", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, models }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { message.value = { type: "error", text: data.error || "Failed to create combo" }; return; }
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
const comboModalOpen = ref(false);
const modelSelectOpen = ref(false);
const marketplaceOpen = ref(false);
const addMcpOpen = ref(false);
const addMcpForm = ref({ name: "", url: "" });
const { copy } = useCopyToClipboard();

function localPluginsSeed() {
  return Array.isArray(statusCowork().localPlugins) ? [...statusCowork().localPlugins] : [];
}
function statusCowork() {
  return props.initialStatus?.cowork || emptyCoworkStatus.cowork;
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
selectedApiKey.value = props.apiKeys?.[0]?.key ?? catalogApiKeys[0]?.key;

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : props.apiKeys || []));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim()
    ? selectedApiKey.value
    : !props.cloudEnabled
      ? "<API_KEY_FROM_DASHBOARD>"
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
  () => props.hasActiveProviders || (props.activeProviders?.length > 0) || catalogProviders.value.length > 0,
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

const visiblePlugins = computed(() => plugins.value.filter((plugin) => plugin.name !== "exa"));


function handleRemoveModel(model) {
  selectedModels.value = selectedModels.value.filter((item) => item !== model);
}
function handleAddModel(model) {
  const value = model?.value || model?.name || model;
  if (!value || selectedModels.value.includes(value)) return;
  selectedModels.value = [...selectedModels.value, value];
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
            <span class="material-symbols-outlined text-[14px] mr-1">settings_backup_restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" class="w-full sm:w-auto" @click="showManualConfigModal = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>
      </template>
    </div>
  </Card>

  <ManualConfigModal :is-open="showManualConfigModal" title="Claude Cowork - Manual Configuration" :configs="manualConfigs" @close="showManualConfigModal = false" />

  <ComboFormModal
    :is-open="comboModalOpen"
    force-prefix="claude-"
    title="Create Cowork Combo"
    :active-providers="props.activeProviders"
    @close="comboModalOpen = false"
    @save="handleComboFormSave"
  />

  <ModelSelectModal
    v-if="modelSelectOpen"
    :is-open="modelSelectOpen"
    :active-providers="props.activeProviders"
    :added-model-values="selectedModels"
    :close-on-select="false"
    title="Select Cowork Model"
    @close="modelSelectOpen = false"
    @select="handleAddModel"
    @deselect="(val) => handleRemoveModel(typeof val === 'string' ? val : val?.value)"
  />

  <McpMarketplaceModal
    :is-open="marketplaceOpen"
    :added-names="plugins.map((plugin) => plugin.name)"
    @close="marketplaceOpen = false"
    @add="addPlugin"
  />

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
