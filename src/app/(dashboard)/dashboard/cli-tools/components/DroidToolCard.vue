<!-- ponytail: port 1:1 dari 9router cli-tools/components/DroidToolCard.js. Status/Apply/Reset nyata ke /api/cli-tools/droid-settings (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, onMounted, watch } from "vue";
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
const previewDroidStatus = {
  installed: true,
  has9Router: true,
  settings: {
    customModels: [
      {
        id: "custom:9Router-0",
        index: 0,
        model: "cc/claude-sonnet-4-5",
        baseUrl: "http://127.0.0.1:20128/v1",
        apiKey: "sk_9router",
        displayName: "cc/claude-sonnet-4-5",
        maxOutputTokens: 131072,
        noImageSupport: false,
        provider: "openai",
      },
    ],
  },
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCloudUrl = "";

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20128" },
  hasActiveProviders: { type: Boolean, default: false },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
  cloudUrl: { type: String, default: "" },
  initialStatus: { type: Object, default: null },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
});

defineEmits(["toggle"]);

const droidStatus = computed(() => liveStatus.value || props.initialStatus || previewDroidStatus);

const liveStatus = ref(null);
const applying = ref(false);
const restoring = ref(false);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/droid-settings", { credentials: "same-origin" });
    if (res.ok) liveStatus.value = await res.json().catch(() => null);
  } catch { /* preview lokal */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/droid-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: getEffectiveBaseUrl.value, apiKey: keyToUse.value, models: modelList.value, activeModel: modelList.value[0] || "" }),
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
    const res = await fetch("/api/cli-tools/droid-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
const checkingDroid = ref(false);
const message = ref(null);
const selectedApiKey = ref("");
const modelList = ref([]);
const modelInput = ref("");
const modalOpen = ref(false);
const showManualConfigModal = ref(false);
const showInstallGuide = ref(false);
const customBaseUrl = ref("");
const { copy } = useCopyToClipboard();

function seedModelList() {
  const existingModels = (droidStatus.value?.settings?.customModels || [])
    .filter((model) => model.id?.startsWith("custom:9Router"))
    .sort((a, b) => (a.index || 0) - (b.index || 0))
    .map((model) => model.model)
    .filter(Boolean);
  if (existingModels.length > 0) {
    modelList.value = existingModels;
    return;
  }
  const legacy = droidStatus.value?.settings?.customModels?.find((model) => model.id === "custom:9Router-0");
  modelList.value = legacy?.model ? [legacy.model] : [];
}
seedModelList();
selectedApiKey.value = props.apiKeys?.[0]?.key ?? previewApiKeys[0].key;

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim()
    ? selectedApiKey.value
    : !props.cloudEnabled
      ? "sk_9router"
      : "<API_KEY_FROM_DASHBOARD>",
);
const getEffectiveBaseUrl = computed(() => {
  const url = customBaseUrl.value || props.baseUrl || "";
  if (!url) return "";
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const getDisplayUrl = computed(() => customBaseUrl.value || `${props.baseUrl}/v1`);
const currentConfig = computed(() =>
  droidStatus.value?.settings?.customModels?.find((model) => model.id?.startsWith("custom:9Router")) || null,
);
const currentBaseUrl = computed(() => currentConfig.value?.baseUrl || "");
const effectiveCloudUrl = computed(() => props.cloudUrl || previewCloudUrl);
const configStatus = computed(() => {
  if (!droidStatus.value?.installed) return null;
  if (!currentConfig.value) return "not_configured";
  return matchKnownEndpoint(currentConfig.value.baseUrl, {
    tunnelPublicUrl: props.tunnelPublicUrl,
    tailscaleUrl: props.tailscaleUrl,
    cloudUrl: props.cloudEnabled ? effectiveCloudUrl.value || null : null,
  })
    ? "configured"
    : "other";
});
const hasProvidersForPicker = computed(
  () => props.hasActiveProviders || (props.activeProviders?.length > 0) || previewModels.length > 0,
);
const modelGroups = computed(() =>
  previewProviders.map((provider) => ({
    ...provider,
    models: previewModels.filter((model) => model.provider === provider.provider),
  })),
);


function addModel() {
  const value = modelInput.value.trim();
  if (!value || modelList.value.includes(value)) return;
  modelList.value = [...modelList.value, value];
  modelInput.value = "";
}
function removeModel(id) {
  modelList.value = modelList.value.filter((model) => model !== id);
}
function handleModelSelect(model) {
  const value = model?.value || model?.name || model;
  if (!value || modelList.value.includes(value)) return;
  modelList.value = [...modelList.value, value];
  modalOpen.value = false;
}
function pickPreviewModel(model) {
  handleModelSelect(model);
}
function onModelInputKeydown(event) {
  if (event.key === "Enter") {
    event.preventDefault();
    addModel();
  }
}

const manualConfigs = computed(() => {
  const settingsContent = {
    customModels: modelList.value.map((modelValue, index) => ({
      model: modelValue,
      id: `custom:9Router-${index}`,
      index,
      baseUrl: getEffectiveBaseUrl.value,
      apiKey: keyToUse.value,
      displayName: modelValue,
      maxOutputTokens: 131072,
      noImageSupport: false,
      provider: "openai",
    })),
  };
  const platform = typeof navigator !== "undefined" ? navigator.platform : "";
  const isWindows = platform?.toLowerCase().includes("win");
  return [{
    filename: isWindows ? "%USERPROFILE%\\.factory\\settings.json" : "~/.factory/settings.json",
    content: JSON.stringify(settingsContent, null, 2),
  }];
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="$emit('toggle')">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img src="/providers/droid.png" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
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
      <div v-if="checkingDroid" class="flex items-center gap-2 text-text-muted">
        <span class="material-symbols-outlined animate-spin">progress_activity</span>
        <span>Checking Factory Droid CLI...</span>
      </div>

      <div v-if="!checkingDroid && droidStatus && !droidStatus.installed" class="flex flex-col gap-4">
        <div class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-yellow-500">warning</span>
            <div class="flex-1">
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Factory Droid CLI not detected locally</p>
              <p class="text-sm text-text-muted">Manual configuration is still available if 9router is deployed on a remote server.</p>
            </div>
          </div>
          <div class="flex items-center gap-2 pl-9">
            <Button variant="secondary" size="sm" class="!bg-yellow-500/20 !border-yellow-500/40 !text-yellow-700 dark:!text-yellow-300 hover:!bg-yellow-500/30" @click="showManualConfigModal = true">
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
              <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">curl -fsSL https://app.factory.ai/cli | sh</code>
            </div>
            <p class="text-text-muted">After installation, run <code class="px-1 bg-black/5 dark:bg-white/5 rounded">droid</code> to verify.</p>
          </div>
        </div>
      </div>

      <template v-if="!checkingDroid && droidStatus?.installed">
        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect
              :value="customBaseUrl || getDisplayUrl"
              :requires-external-url="tool.requiresExternalUrl"
              :tunnel-enabled="props.tunnelEnabled"
              :tunnel-public-url="props.tunnelPublicUrl"
              :tailscale-enabled="props.tailscaleEnabled"
              :tailscale-url="props.tailscaleUrl"
              :cloud-enabled="props.cloudEnabled"
              :cloud-url="effectiveCloudUrl"
              :current-url="currentBaseUrl"
              @update:value="customBaseUrl = $event"
            />
          </div>

          <div v-if="currentConfig?.baseUrl" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">
              {{ currentConfig.baseUrl }}
            </span>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="props.cloudEnabled" />
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">
              Models <span v-if="modelList.length > 0" class="text-primary">({{ modelList.length }})</span>
            </span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="flex-1 flex flex-col gap-1">
              <div v-if="modelList.length > 0" class="flex flex-col gap-0.5 mb-1">
                <div v-for="modelValue in modelList" :key="modelValue" class="flex items-center gap-1.5 px-2 py-1 bg-bg-secondary rounded border border-border">
                  <span class="flex-1 text-xs font-mono truncate">{{ modelValue }}</span>
                  <button type="button" class="text-text-muted hover:text-red-500 transition-colors shrink-0" title="Remove" @click="removeModel(modelValue)">
                    <span class="material-symbols-outlined text-[12px]">close</span>
                  </button>
                </div>
              </div>
              <div class="flex items-center gap-1.5">
                <input
                  v-model="modelInput"
                  type="text"
                  placeholder="provider/model-id"
                  class="h-9 w-full min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                  @keydown="onModelInputKeydown"
                />
                <button
                  type="button"
                  :disabled="!hasProvidersForPicker"
                  :class="hasProvidersForPicker ? 'bg-surface border-border hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'"
                  class="h-9 rounded-full px-3 border text-xs shrink-0"
                  @click="modalOpen = true"
                >
                  Select
                </button>
                <button type="button" :disabled="!modelInput.trim()" class="h-9 rounded-full px-3 border lg-inset hover:border-brand-500 text-xs shrink-0 disabled:opacity-50" title="Add model" @click="addModel">
                  <span class="material-symbols-outlined text-[14px]">add</span>
                </button>
              </div>
            </div>
          </div>
        </div>

        <div v-if="message" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
          <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
          <span>{{ message.text }}</span>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <!-- ponytail: Apply/Reset nyata memanggil API settings (handler handleApply/handleReset); error server ditampilkan via message. -->
          <Button variant="primary" size="md" :disabled="modelList.length === 0" @click="handleApply">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply
          </Button>
          <Button variant="secondary" size="md" :disabled="!droidStatus?.has9Router" @click="handleReset">
            <span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" @click="showManualConfigModal = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>
      </template>
    </div>
  </Card>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modalOpen" title="Select Model for Factory Droid" size="lg" @close="modalOpen = false">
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
            :class="`rounded-[12px] border px-3 py-2 text-left text-xs transition ${modelList.includes(model.value) ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border bg-surface-2 text-text-main hover:bg-surface-3'}`"
            @click="pickPreviewModel(model)"
          >
            <span class="flex items-center gap-1">
              <span v-if="modelList.includes(model.value)" class="material-symbols-outlined text-[12px]">check</span>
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

  <ManualConfigModal :is-open="showManualConfigModal" title="Factory Droid - Manual Configuration" :configs="manualConfigs" @close="showManualConfigModal = false" />
</template>
