<!-- ponytail: port 1:1 dari 9router cli-tools/components/CodexToolCard.js. Status/Apply/Reset/profil nyata ke /api/cli-tools/codex-settings + /api/cli-tools/codex-profiles terdaftar di proxy.rs (POST/DELETE codex-settings & codex-profiles seam 501: error server ditampilkan apa adanya, jangan sukses palsu). SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, watch, onMounted } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import BaseUrlSelect from "./BaseUrlSelect.vue";
import ApiKeySelect from "./ApiKeySelect.vue";
import { matchKnownEndpoint } from "./cliEndpointMatch.vue";
import { getCurrentCodexProviderSettings, deriveProfileNameFromModel } from "./codexConfig.vue";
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
const previewStatus = {
  installed: true,
  config: `model = "${previewModels[0].value}"\ndefault_subagent_model = "${previewModels[0].value}"\nmodel_provider = "9router"\n\n[model_providers.9router]\nname = "9Router"\nbase_url = "http://127.0.0.1:20128/v1"\nwire_api = "responses"\n\n[model_providers.9router.http_headers]\nAuthorization = "Bearer sk_9router"\n`,
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProfiles = [
  { name: "claude", model: "cc/claude-sonnet-4-5", command: "codex -p claude" },
  { name: "gemini", model: "gm/gemini-2.5-pro", command: "codex -p gemini" },
];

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

const codexStatus = ref(props.initialStatus || previewStatus);

async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/codex-settings", { credentials: "same-origin" });
    if (res.ok) codexStatus.value = await res.json().catch(() => codexStatus.value);
  } catch { /* preview lokal */ }
}
function serverErrorText(data, fallback) {
  const err = data?.error;
  if (typeof err === "string" && err) return err;
  if (typeof err?.message === "string" && err.message) return err.message;
  return fallback;
}
async function fetchProfiles() {
  try {
    const res = await fetch("/api/cli-tools/codex-profiles", { credentials: "same-origin" });
    if (res.ok) {
      const data = await res.json().catch(() => ({}));
      // Backend GET mengembalikan nama profil string[]; normalisasi ke objek tampilan lokal.
      if (Array.isArray(data?.profiles)) {
        profiles.value = data.profiles.map((x) => {
          if (typeof x === "string") return { name: x, model: "", command: `codex -p ${x}` };
          return x;
        });
      }
    }
  } catch { /* preview lokal */ }
}
onMounted(() => { checkStatus(); fetchProfiles(); });
watch(() => props.isExpanded, (v) => { if (v) { checkStatus(); fetchProfiles(); } });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/codex-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: effectiveBaseUrl.value, apiKey: keyToUse.value, model: selectedModel.value, subagentModel: subagentModel.value || selectedModel.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings applied!" }; checkStatus(); }
    else message.value = { type: "error", text: serverErrorText(data, "Failed to apply settings") };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings" }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/codex-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: serverErrorText(data, "Failed to reset settings") };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
async function handleAddProfile() {
  const name = aliasInput.value.trim();
  const model = modelInput.value.trim();
  if (!name || !model) return;
  try {
    const res = await fetch("/api/cli-tools/codex-profiles", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, model }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { aliasInput.value = ""; modelInput.value = ""; fetchProfiles(); }
    else message.value = { type: "error", text: serverErrorText(data, "Failed to add profile") };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to add profile" }; }
}
const message = ref(null);
const applying = ref(false);
const restoring = ref(false);
const showInstallGuide = ref(false);
const showManual = ref(false);
const modelModalOpen = ref(false);
const modelModalTitle = ref("Select Model for Codex");
const modelTarget = ref("model");
const customBaseUrl = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || previewApiKeys[0].key);
const selectedModel = ref("");
const subagentModel = ref("");
const aliasInput = ref("");
const modelInput = ref("");
const copiedCommand = ref("");
const profiles = ref(previewProfiles.map((p) => ({ ...p })));
const { copy } = useCopyToClipboard();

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
    if (value) codexStatus.value = value;
  },
);
watch(
  () => codexStatus.value?.config,
  (config) => {
    if (!config) return;
    const { baseUrl, apiKey } = getCurrentCodexProviderSettings(config);
    if (baseUrl) customBaseUrl.value = baseUrl;
    if (apiKey) selectedApiKey.value = apiKey;
    const modelMatch = config.match(/^model\s*=\s*"([^"]+)"/m);
    if (modelMatch) selectedModel.value = modelMatch[1];
    const subagentMatch = config.match(/^default_subagent_model\s*=\s*"([^"]+)"/m);
    if (subagentMatch) subagentModel.value = subagentMatch[1];
  },
  { immediate: true },
);

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const hasCatalogModels = computed(() => previewModels.length > 0);
const keyToUse = computed(() =>
  selectedApiKey.value?.trim() ? selectedApiKey.value : !props.cloudEnabled ? "sk_9router" : "<API_KEY_FROM_DASHBOARD>",
);
const effectiveBaseUrl = computed(() => {
  const url = (customBaseUrl.value || `${props.baseUrl}/v1`).replace(/\/+$/, "");
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const currentBaseUrl = computed(() => getCurrentCodexProviderSettings(codexStatus.value?.config).baseUrl);
const configStatus = computed(() => {
  if (!codexStatus.value?.installed) return null;
  if (!codexStatus.value.config) return "not_configured";
  return matchKnownEndpoint(currentBaseUrl.value, { tunnelPublicUrl: props.tunnelPublicUrl, tailscaleUrl: props.tailscaleUrl }) ? "configured" : "other";
});
const isInstalled = computed(() => codexStatus.value?.installed === true);
const canApply = computed(() => !!(selectedApiKey.value && selectedModel.value));


function handleToggle() {
  if (typeof props.onToggle === "function") props.onToggle();
  else emit("toggle");
}
function openModelPicker(target, title) {
  modelTarget.value = target;
  modelModalTitle.value = title;
  modelModalOpen.value = true;
}
function handleModelSelect(model) {
  if (modelTarget.value === "subagent") {
    subagentModel.value = model.value;
  } else if (modelTarget.value === "profile") {
    modelInput.value = model.value;
    const providerName = model.provider || (model.value.includes("/") ? model.value.split("/")[0] : model.value);
    aliasInput.value = deriveProfileNameFromModel(providerName, profiles.value.map((p) => p.name));
  } else {
    selectedModel.value = model.value;
    if (!subagentModel.value) subagentModel.value = model.value;
  }
  modelModalOpen.value = false;
}
function handleModelInputTyping(value) {
  modelInput.value = value;
  const provider = value.includes("/") ? value.split("/")[0] : value;
  aliasInput.value = deriveProfileNameFromModel(provider, profiles.value.map((p) => p.name));
}
function copyCommand(cmd) {
  copy(cmd, "command");
  copiedCommand.value = cmd;
  setTimeout(() => { copiedCommand.value = ""; }, 2000);
}
async function deleteProfile(name) {
  // Backend DELETE /api/cli-tools/codex-profiles seam 501; tampilkan error server apa adanya, hanya hapus lokal bila sukses.
  try {
    const res = await fetch(`/api/cli-tools/codex-profiles?name=${encodeURIComponent(name)}`, { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { profiles.value = profiles.value.filter((p) => p.name !== name); }
    else message.value = { type: "error", text: serverErrorText(data, "Failed to delete profile") };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to delete profile" }; }
}

const manualConfigs = computed(() => {
  const effectiveSubagentModel = subagentModel.value || selectedModel.value;
  const configContent = `# 9Router Configuration for Codex CLI
model = "${selectedModel.value}"
model_provider = "9router"

[model_providers.9router]
name = "9Router"
base_url = "${effectiveBaseUrl.value}"
wire_api = "responses"

[model_providers.9router.http_headers]
Authorization = "Bearer ${keyToUse.value}"

[agents]
default_subagent_model = "${effectiveSubagentModel}"
`;
  return [{ filename: "~/.codex/config.toml", content: configContent }];
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="handleToggle">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img src="/providers/codex.png" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" sizes="32px" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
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
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Codex CLI not detected locally</p>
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
              <p class="text-text-muted mb-1">macOS / Linux / Windows:</p>
              <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">npm install -g @openai/codex</code>
            </div>
            <p class="text-text-muted">After installation, run <code class="px-1 bg-black/5 dark:bg-white/5 rounded">codex</code> to verify.</p>
            <div class="pt-2 border-t border-border">
              <p class="text-text-muted text-xs">
                Codex reads custom providers from <code class="px-1 bg-black/5 dark:bg-white/5 rounded">~/.codex/config.toml</code>.
                Click "Apply" to auto-configure.
              </p>
            </div>
          </div>
        </div>
      </div>

      <div v-if="isInstalled" class="contents">
        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect v-model="customBaseUrl" :requires-external-url="tool.requiresExternalUrl" :tunnel-enabled="tunnelEnabled" :tunnel-public-url="tunnelPublicUrl" :tailscale-enabled="tailscaleEnabled" :tailscale-url="tailscaleUrl" :current-url="currentBaseUrl" />
          </div>

          <div v-if="codexStatus?.config && currentBaseUrl" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">{{ currentBaseUrl }}</span>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="cloudEnabled" />
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="relative w-full min-w-0">
              <input type="text" v-model="selectedModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
              <button v-if="selectedModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="selectedModel = ''">
                <span class="material-symbols-outlined" style="font-size: 14px">close</span>
              </button>
            </div>
            <button type="button" :disabled="!hasCatalogModels" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openModelPicker('model', 'Select Model for Codex')">
              Select Model
            </button>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Subagent Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="relative w-full min-w-0">
              <input type="text" v-model="subagentModel" :placeholder="selectedModel || 'provider/model-id (defaults to main model)'" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
              <button v-if="subagentModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear (will use main model)" @click="subagentModel = ''">
                <span class="material-symbols-outlined" style="font-size: 14px">close</span>
              </button>
            </div>
            <button type="button" :disabled="!hasCatalogModels" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openModelPicker('subagent', 'Select Subagent Model for Codex')">
              Select Model
            </button>
          </div>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <!-- ponytail: Apply nyata POST /api/cli-tools/codex-settings (seam 501 di backend; error server ditampilkan via message). -->

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
        <span>{{ message.text }}</span>
      </div>
          <Button variant="primary" size="md" :disabled="!canApply || applying" @click="handleApply">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply
          </Button>
          <!-- ponytail: Reset nyata DELETE /api/cli-tools/codex-settings (seam 501; error server ditampilkan). -->
          <Button variant="secondary" size="md" :disabled="restoring" @click="handleReset">
            <span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" @click="showManual = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>

        <div class="mt-4 pt-4 border-t border-border flex flex-col gap-3">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
              <span class="text-xs font-semibold text-text-main flex items-center gap-1.5">
                <span class="material-symbols-outlined text-[16px] text-primary">layers</span>
                Additional Models
              </span>
              <span v-if="profiles.length > 0" class="px-1.5 py-0.2 bg-brand-500/10 text-primary text-[10px] font-medium rounded-full">{{ profiles.length }}</span>
            </div>
          </div>

          <div class="flex flex-col gap-1.5 p-2.5 bg-surface/40 border border-border rounded-lg">
            <div class="grid grid-cols-1 gap-2 sm:grid-cols-[10rem_1fr_auto_auto] sm:items-center">
              <input
                type="text"
                :value="aliasInput"
                placeholder="Alias (e.g. claude)"
                class="h-9 w-full min-w-0 rounded-full px-3 font-mono text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                @input="aliasInput = $event.target.value.toLowerCase().replace(/[^a-z0-9_-]/g, '')"
              />
              <div class="relative w-full min-w-0">
                <input
                  type="text"
                  :value="modelInput"
                  placeholder="provider/model-id"
                  class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                  @input="handleModelInputTyping($event.target.value)"
                />
                <button v-if="modelInput" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="modelInput = ''">
                  <span class="material-symbols-outlined" style="font-size: 14px">close</span>
                </button>
              </div>
              <button
                type="button"
                :disabled="!hasCatalogModels"
                :class="`w-full sm:w-auto h-9 rounded-full px-3 text-xs transition-colors whitespace-nowrap sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`"
                @click="openModelPicker('profile', 'Select Model for Codex CLI')"
              >
                Select Model
              </button>
              <!-- ponytail: Add profil nyata POST /api/cli-tools/codex-profiles (seam 501; error server ditampilkan). -->
              <Button variant="primary" size="md" :disabled="!aliasInput.trim() || !modelInput.trim()" class="whitespace-nowrap" @click="handleAddProfile">
                <span class="material-symbols-outlined text-[15px] mr-1">add</span>
                Add
              </Button>
            </div>
          </div>

          <div v-if="profiles.length === 0" class="flex flex-col items-center justify-center p-4 border border-dashed border-border rounded-lg text-center bg-surface/30">
            <span class="material-symbols-outlined text-[20px] text-text-muted mb-1 opacity-60">terminal</span>
            <p class="text-xs text-text-muted">
              Only the main model is active. Add an alias above to configure more models for Codex CLI.
            </p>
          </div>
          <div v-else class="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <div v-for="p in profiles" :key="p.name" class="group flex items-center justify-between gap-2 p-2.5 bg-surface/50 border border-border hover:border-border-hover rounded-lg transition-colors">
              <div class="flex items-center gap-2.5 min-w-0">
                <div class="size-6 flex items-center justify-center shrink-0 rounded bg-black/5 dark:bg-white/5 p-0.5">
                  <ProviderIcon :provider-id="p.model.includes('/') ? p.model.split('/')[0] : p.name" :size="18" :fallback-text="p.name.slice(0, 2).toUpperCase()" />
                </div>
                <div class="min-w-0 flex flex-col">
                  <span class="font-medium text-xs text-text-main truncate">{{ p.name }}</span>
                  <span class="text-[11px] text-text-muted truncate font-mono">{{ p.model }}</span>
                </div>
              </div>
              <div class="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  :class="`flex items-center gap-1 px-2 py-1 rounded text-[11px] font-mono border transition-all ${copiedCommand === p.command ? 'bg-green-500/10 border-green-500/30 text-green-600 dark:text-green-400' : 'bg-surface border-border text-text-muted hover:text-text-main hover:border-brand-500/50 cursor-pointer'}`"
                  title="Click to copy command"
                  @click="copyCommand(p.command)"
                >
                  <span class="material-symbols-outlined text-[13px]">{{ copiedCommand === p.command ? "check" : "terminal" }}</span>
                  <span class="hidden md:inline">{{ p.command }}</span>
                  <span class="md:hidden">copy</span>
                </button>
                <button
                  type="button"
                  :aria-label="`Delete profile ${p.name}`"
                  class="p-1 text-text-muted hover:text-red-500 opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 transition-opacity rounded"
                  title="Delete model"
                  @click="deleteProfile(p.name)"
                >
                  <span class="material-symbols-outlined text-[15px]">close</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Card>

  <!-- Manual Config (padanan lokal ManualConfigModal asal) -->
  <ManualConfigModal :is-open="showManual" title="Codex CLI - Manual Configuration" :configs="manualConfigs" @close="showManual = false" />

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modelModalOpen" :title="modelModalTitle" size="lg" @close="modelModalOpen = false">
    <div class="flex flex-col gap-3">
      <div v-for="group in previewProviders" :key="group.provider" class="rounded-[16px] border border-border bg-surface-2 p-2">
        <div class="flex items-center gap-2 px-2 py-1.5">
          <ProviderIcon :provider-id="group.provider" :size="18" :fallback-text="group.provider.slice(0, 2).toUpperCase()" />
          <span class="text-sm font-semibold text-text-main">{{ group.name }}</span>
        </div>
        <div class="grid gap-1.5 sm:grid-cols-2">
          <button
            v-for="m in previewModels.filter((x) => x.provider === group.provider)"
            :key="m.value"
            type="button"
            class="rounded-[12px] border border-border bg-surface-2 px-3 py-2 text-left text-xs text-text-main hover:bg-surface-3 transition"
            @click="handleModelSelect(m)"
          >
            <span class="block truncate font-medium">{{ m.label }}</span>
            <span class="block truncate text-[11px] text-text-muted">{{ m.value }}</span>
          </button>
        </div>
      </div>
      <p v-if="previewModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>
</template>
