<!-- ponytail: port 1:1 dari 9router cli-tools/components/OpenCodeToolCard.js. Status/Apply/Reset nyata ke /api/cli-tools/opencode-settings (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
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

// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.

// ponytail: data hanya dari props parent (ToolDetailClient fetch katalog nyata);
// bentuk kosong dipertahankan agar rantai null-safe tanpa data karangan.
const catalogProviders = computed(() => props.catalogProviders || []);
const catalogModels = computed(() => props.catalogModels || []);
const catalogApiKeys = [];
const emptyOpenCodeStatus = { installed: false, has9Router: false };

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20228" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
  initialStatus: { type: Object, default: null },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
  catalogProviders: { type: Array, default: () => [] },
  catalogModels: { type: Array, default: () => [] },
});

defineEmits(["toggle"]);

const status = computed(() => liveStatus.value || props.initialStatus || emptyOpenCodeStatus);

const liveStatus = ref(null);
const applying = ref(false);
const restoring = ref(false);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/opencode-settings", { credentials: "same-origin" });
    if (res.ok) liveStatus.value = await res.json().catch(() => null);
  } catch { /* kosong sampai status nyata termuat */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/opencode-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: getEffectiveBaseUrl.value, apiKey: keyToUse.value, models: selectedModels.value, activeModel: activeModel.value === "" ? "" : (activeModel.value || selectedModels.value[0]), subagentModel: subagentModel.value }),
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
    const res = await fetch("/api/cli-tools/opencode-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
const checking = ref(false);
const message = ref(null);
const showInstallGuide = ref(false);
const selectedApiKey = ref("");
const selectedModels = ref([]);
const activeModel = ref("");
const subagentModel = ref("");
const modalOpen = ref(false);
const subagentModalOpen = ref(false);
const showManualConfigModal = ref(false);
const customBaseUrl = ref("");
const { copy } = useCopyToClipboard();

selectedModels.value = Array.isArray(status.value?.opencode?.models)
  ? [...status.value.opencode.models]
  : [];
activeModel.value = status.value?.opencode?.activeModel || "";
if (status.value?.config?.agent?.explorer?.model?.startsWith("9router/")) {
  subagentModel.value = status.value.config.agent.explorer.model.replace("9router/", "");
}
selectedApiKey.value = props.apiKeys?.[0]?.key ?? catalogApiKeys[0]?.key;

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : props.apiKeys || []));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim()
    ? selectedApiKey.value
    : !props.cloudEnabled
      ? "<API_KEY_FROM_DASHBOARD>"
      : "<API_KEY_FROM_DASHBOARD>",
);
const currentBaseUrl = computed(
  () => status.value?.config?.provider?.["9router"]?.options?.baseURL || "",
);
const configStatus = computed(() => {
  if (!status.value?.installed) return null;
  if (!status.value.config) return "not_configured";
  if (!status.value.has9Router) return "not_configured";
  return matchKnownEndpoint(currentBaseUrl.value, {
    tunnelPublicUrl: props.tunnelPublicUrl,
    tailscaleUrl: props.tailscaleUrl,
  })
    ? "configured"
    : "other";
});
const getEffectiveBaseUrl = computed(() => {
  const url = customBaseUrl.value || props.baseUrl || "";
  if (!url) return "";
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const getDisplayUrl = computed(() => customBaseUrl.value || `${props.baseUrl}/v1`);
const hasProvidersForPicker = computed(
  () => (props.activeProviders?.length > 0) || catalogModels.value.length > 0,
);
const modelGroups = computed(() =>
  catalogProviders.value.map((provider) => ({
    ...provider,
    models: catalogModels.value.filter((model) => model.provider === provider.provider),
  })),
);

async function saveModels(models) {
  try {
    const validActiveModel = models.includes(activeModel.value) ? activeModel.value : (models[0] || "");
    await fetch("/api/cli-tools/opencode-settings", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        baseUrl: getEffectiveBaseUrl.value,
        apiKey: keyToUse.value,
        models,
        activeModel: validActiveModel,
        subagentModel: subagentModel.value,
      }),
    });
  } catch { /* ponytail: gagal diam seperti asal (console.log saja) */ }
}

async function onChipClick(model) {
  if (model === activeModel.value) {
    try {
      const res = await fetch("/api/cli-tools/opencode-settings", {
        method: "PATCH",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ clearActiveModel: true }),
      });
      if (res.ok) {
        activeModel.value = "";
        checkStatus();
      } else {
        const data = await res.json().catch(() => ({}));
        message.value = { type: "error", text: data?.error || "Failed to clear active model" };
      }
    } catch (e) {
      message.value = { type: "error", text: e?.message || "Failed to clear active model" };
    }
  } else {
    activeModel.value = model;
  }
}
async function removeModel(model) {
  try {
    const res = await fetch(`/api/cli-tools/opencode-settings?model=${encodeURIComponent(model)}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) {
      selectedModels.value = selectedModels.value.filter((current) => current !== model);
      if (activeModel.value === model) activeModel.value = "";
      checkStatus();
    } else {
      const data = await res.json().catch(() => ({}));
      message.value = { type: "error", text: data?.error || "Failed to remove model" };
    }
  } catch (e) {
    message.value = { type: "error", text: e?.message || "Failed to remove model" };
  }
}
function pickkosongModel(model) {
  if (subagentModalOpen.value) {
    subagentModel.value = model.value;
    subagentModalOpen.value = false;
    return;
  }
  if (selectedModels.value.includes(model.value)) {
    const remaining = selectedModels.value.filter((current) => current !== model.value);
    selectedModels.value = remaining;
    if (activeModel.value === model.value) activeModel.value = remaining[0] || "";
  } else {
    selectedModels.value = [...selectedModels.value, model.value];
    if (!activeModel.value) activeModel.value = model.value;
  }
}
function closeAddModelModal() {
  modalOpen.value = false;
  saveModels([...selectedModels.value]);
}

const manualConfigs = computed(() => {
  const modelsToShow = selectedModels.value.length > 0 ? selectedModels.value : ["provider/model-id"];
  const activeModelToShow = activeModel.value || selectedModels.value[0] || modelsToShow[0];
  const effectiveSubagentModel = subagentModel.value || activeModelToShow;
  const modelsObj = {};
  modelsToShow.forEach((modelValue) => {
    modelsObj[modelValue] = {
      name: modelValue,
      modalities: { input: ["text", "image"], output: ["text"] },
    };
  });
  return [{
    filename: "~/.config/opencode/opencode.json",
    content: JSON.stringify({
      provider: {
        "9router": {
          npm: "@ai-sdk/openai-compatible",
          options: { baseURL: getEffectiveBaseUrl.value, apiKey: keyToUse.value },
          models: modelsObj,
        },
      },
      model: `9router/${activeModelToShow}`,
      agent: {
        explorer: {
          description: "Fast explorer subagent for codebase exploration",
          mode: "subagent",
          model: `9router/${effectiveSubagentModel}`,
        },
      },
    }, null, 2),
  }];
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="$emit('toggle')">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img src="/providers/opencode.png" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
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
      <div v-if="checking" class="flex items-center gap-2 text-text-muted">
        <span class="material-symbols-outlined animate-spin">progress_activity</span>
        <span>Checking OpenCode CLI...</span>
      </div>

      <div v-if="!checking && status && !status.installed" class="flex flex-col gap-4">
        <div class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-yellow-500">warning</span>
            <div class="flex-1">
              <p class="font-medium text-yellow-600 dark:text-yellow-400">OpenCode CLI not detected locally</p>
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
              <p class="text-text-muted mb-1">macOS / Linux:</p>
              <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">npm install -g opencode-ai</code>
            </div>
            <p class="text-text-muted">After installation, run <code class="px-1 bg-black/5 dark:bg-white/5 rounded">opencode</code> to verify.</p>
          </div>
        </div>
      </div>

      <template v-if="!checking && status?.installed">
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
              :current-url="currentBaseUrl"
              @update:value="customBaseUrl = $event"
            />
          </div>

          <div v-if="status?.config?.provider?.['9router']?.options?.baseURL" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">
              {{ status.config.provider["9router"].options.baseURL }}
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
            <div class="flex-1 flex flex-col gap-2">
              <div class="flex flex-wrap items-center gap-1.5 min-h-9 px-3 py-1.5 lg-inset rounded-[18px]">
                <span v-if="selectedModels.length === 0" class="text-xs text-text-muted">No models selected</span>
                <span
                  v-for="modelValue in selectedModels"
                  :key="modelValue"
                  :class="modelValue === activeModel
                    ? 'bg-brand-500/10 text-primary border border-brand-500'
                    : 'bg-black/5 dark:bg-white/5 text-text-muted border border-transparent hover:border-border'"
                  class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs cursor-pointer transition-colors"
                  :title="modelValue === activeModel ? 'Click to clear active model' : 'Click to set as active'"
                  @click="onChipClick(modelValue)"
                >
                  <span v-if="modelValue === activeModel" class="material-symbols-outlined text-[10px]">star</span>
                  {{ modelValue }}
                  <button type="button" class="ml-0.5 hover:text-red-500" @click.stop="removeModel(modelValue)">
                    <span class="material-symbols-outlined text-[12px]">close</span>
                  </button>
                </span>
              </div>
              <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
                <button
                  type="button"
                  :disabled="!hasProvidersForPicker"
                  :class="hasProvidersForPicker ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'"
                  class="h-9 rounded-full px-3 border text-xs transition-colors"
                  @click="modalOpen = true"
                >Add Model</button>
                <span class="text-xs text-text-muted">
                  <template v-if="selectedModels.length > 0 && activeModel">
                    Active: <span class="text-primary">{{ activeModel }}</span>
                  </template>
                  <span v-else-if="selectedModels.length > 0" class="text-yellow-500">Click a model to set/clear active</span>
                  <template v-else>Select models to add</template>
                </span>
              </div>
            </div>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Subagent Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <input
              v-model="subagentModel"
              type="text"
              placeholder="provider/model-id (defaults to main model)"
              class="h-9 w-full min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
            />
            <button
              type="button"
              :disabled="!hasProvidersForPicker"
              :class="hasProvidersForPicker ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'"
              class="h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0"
              @click="subagentModalOpen = true"
            >
              Select Model
            </button>
            <button
              v-if="subagentModel"
              type="button"
              class="p-1 text-text-muted hover:text-red-500 rounded transition-colors"
              title="Clear (will use main model)"
              @click="subagentModel = ''"
            >
              <span class="material-symbols-outlined" style="font-size: 14px">close</span>
            </button>
          </div>
        </div>

        <div v-if="message" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
          <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
          <span>{{ message.text }}</span>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <!-- ponytail: Apply/Reset nyata memanggil API settings (handler handleApply/handleReset); error server ditampilkan via message. -->
          <Button variant="primary" size="md" :disabled="selectedModels.length === 0" @click="handleApply">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply
          </Button>
          <Button variant="secondary" size="md" :disabled="!status.has9Router" @click="handleReset">
            <span class="material-symbols-outlined text-[14px] mr-1">settings_backup_restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" @click="showManualConfigModal = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>
      </template>
    </div>
  </Card>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker data kosong dalam file ini dipertahankan karena hanya model katalog (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modalOpen" title="Add Model for OpenCode" size="lg" @close="closeAddModelModal">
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
            @click="pickkosongModel(model)"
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
      <p v-if="catalogModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker data kosong dalam file ini dipertahankan karena hanya model katalog (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="subagentModalOpen" title="Select Subagent Model for OpenCode" size="lg" @close="subagentModalOpen = false">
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
            :class="`rounded-[12px] border px-3 py-2 text-left text-xs transition ${subagentModel === model.value ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border bg-surface-2 text-text-main hover:bg-surface-3'}`"
            @click="pickkosongModel(model)"
          >
            <span class="flex items-center gap-1">
              <span v-if="subagentModel === model.value" class="material-symbols-outlined text-[12px]">check</span>
              <span class="min-w-0 flex-1">
                <span class="block truncate font-medium">{{ model.label }}</span>
                <span class="block truncate text-[11px] text-text-muted">{{ model.value }}</span>
              </span>
            </span>
          </button>
        </div>
      </div>
      <p v-if="catalogModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>

  <ManualConfigModal :is-open="showManualConfigModal" title="OpenCode - Manual Configuration" :configs="manualConfigs" @close="showManualConfigModal = false" />
</template>
