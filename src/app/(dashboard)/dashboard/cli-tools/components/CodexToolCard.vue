<!-- ponytail: port visual 1:1 dari 9router cli-tools/components/CodexToolCard.js. Status CLI lokal asal (fetch status/settings) tidak dipanggil di slice statis ini — tahap "installed" dirender statis; tombol Apply/Reset server dibuat disabled (handler no-op) agar tidak pura-pura sukses. Manual Config + copy ke clipboard lokal dipertahankan. Shared ModelSelectModal/ManualConfigModal belum terport Vue -> dirender lokal setara di file ini. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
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
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  hasActiveProviders: { type: Boolean, default: false },
  cloudEnabled: { type: Boolean, default: false },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
  modelMappings: { type: Object, default: () => ({}) },
});

const emit = defineEmits(["toggle", "modelMappingChange"]);

const showManual = ref(false);
const manualCopied = ref(null);
const modelModalOpen = ref(false);
const modelModalTitle = ref("Select Model");
const modelTarget = ref("");
const selectedApiKey = ref(previewApiKeys[0].key);
const customBaseUrl = ref("");
const showInstallGuide = ref(false);
const selectedModel = ref("");
const selectedModels = ref([]);
const copiedField = ref(null);

const subagentModel = ref("");
const copiedCommand = ref("");
const profileName = ref("");
const profiles = ref([]);
const { copy } = useCopyToClipboard();

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim() ? selectedApiKey.value : !props.cloudEnabled ? "sk_9router" : "<API_KEY_FROM_DASHBOARD>",
);
const effectiveBaseUrl = computed(() => {
  const url = (customBaseUrl.value || `${props.baseUrl}/v1`).replace(/\/+$/, "");
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const displayBaseUrl = computed(() => customBaseUrl.value || `${props.baseUrl}/v1`);
const catalogModelCount = computed(() => previewModels.length);

// ponytail: Apply/Reset asal selalu memanggil API settings tool ini — dibuat non-operasional di slice statis (jangan tampilkan sukses palsu).
function noopServerAction() {}

function openModelPicker(target, title) {
  modelTarget.value = target;
  modelModalTitle.value = title || "Select Model";
  modelModalOpen.value = true;
}

function removeListModel(m) {
  if (selectedModels.value.includes(m)) selectedModels.value = selectedModels.value.filter((x) => x !== m);
}

function onModelPicked(value) {
  handleModelPicked(value); return;
  if (modelTarget.value === "__list__") {
    if (!selectedModels.value.includes(value)) selectedModels.value = [...selectedModels.value, value];
  } else if (modelTarget.value) {
    selectedModel.value = value;
  }
}

function pickPreviewModel(model) {
  onModelPicked(model.value);
  modelModalOpen.value = false;
}

function copyManual(text, index) {
  copy(text, `manual-${index}`);
  manualCopied.value = index;
  setTimeout(() => { manualCopied.value = null; }, 2000);
}

function copyText(text, id) {
  copy(text, id);
  copiedField.value = id;
  setTimeout(() => { copiedField.value = null; }, 2000);
}

function openModelPickerRow() { openModelPicker("model", "Select Model"); }
function clearModel() { selectedModel.value = ""; }
function handleModelPicked(value) {
  if (modelTarget.value === "subagentModel") { subagentModel.value = value; return; }
  selectedModel.value = value;
  if (!subagentModel.value) subagentModel.value = value;
}
function openSubagentPicker() { openModelPicker("subagentModel", "Select Subagent Model for Codex"); }
const manualConfigs = computed(() => {
const effSub = subagentModel.value || selectedModel.value;
const content = `# 9Router Configuration for Codex CLI
model = "${selectedModel.value}"
model_provider = "9router"

[model_providers.9router]
name = "9Router"
base_url = "${effectiveBaseUrl.value}"
wire_api = "responses"

[model_providers.9router.http_headers]
Authorization = "Bearer ${keyToUse.value}"

[agents]
default_subagent_model = "${effSub}"
`;
return [{ filename: "~/.codex/config.toml", content }];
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
            <span class="px-1.5 py-0.5 text-[10px] font-medium bg-green-500/10 text-green-600 dark:text-green-400 rounded-full">Connected</span>
            <span class="px-1.5 py-0.5 text-[10px] font-medium bg-yellow-500/10 text-yellow-600 dark:text-yellow-400 rounded-full">Not configured</span>
            <span class="px-1.5 py-0.5 text-[10px] font-medium bg-blue-500/10 text-blue-600 dark:text-blue-400 rounded-full">Other</span>
          </div>
          <p class="text-xs text-text-muted truncate">{{ tool.description }}</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-4 pt-4 border-t border-border flex flex-col gap-4">
      <div class="flex flex-col gap-4">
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
              <span class="material-symbols-outlined text-[18px] mr-1">content_copy</span> Manual Config
            </Button>
            <Button variant="outline" size="sm" @click="showInstallGuide = !showInstallGuide">
              <span class="material-symbols-outlined text-[18px] mr-1">{{ showInstallGuide ? "expand_less" : "help" }}</span>
              {{ showInstallGuide ? "Hide" : "How to Install" }}
            </Button>
          </div>
        </div>
        <div v-if="showInstallGuide" class="p-4 bg-surface border border-border rounded-lg">
          <h4 class="font-medium mb-3">Installation Guide</h4>
<div class="space-y-3 text-sm"><div><p class="text-text-muted mb-1">macOS / Linux / Windows:</p><code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">npm install -g @openai/codex</code></div><p class="text-text-muted">After installation, run <code class="px-1 bg-black/5 dark:bg-white/5 rounded">codex</code> to verify.</p></div><p class="text-text-muted mt-2">Codex reads custom providers from <code class="px-1 bg-black/5 dark:bg-white/5 rounded">~/.codex/config.toml</code></p>        </div>
      </div>

      <!-- ponytail: tahap installed dirender statis setara asal (status lokal asal tidak di-fetch). -->
      <div class="flex flex-col gap-4">
        
        <div class="flex flex-col gap-2">
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <BaseUrlSelect v-model="customBaseUrl" :requires-external-url="tool.requiresExternalUrl" :tunnel-enabled="tunnelEnabled" :tunnel-public-url="tunnelPublicUrl" :tailscale-enabled="tailscaleEnabled" :tailscale-url="tailscaleUrl" />
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">{{ displayBaseUrl }}</span>
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="cloudEnabled" />
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right">Model</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <div class="flex items-center gap-2 min-w-0">
                    <div class="relative flex-1 min-w-0">
                      <input type="text" v-model="selectedModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
                      <button v-if="selectedModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="selectedModel = ''"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
                    </div>
                    <button type="button" :disabled="!catalogModelCount" :class="!catalogModelCount ? 'lg-inset opacity-50 cursor-not-allowed' : 'lg-inset text-text-main hover:border-brand-500 cursor-pointer'" class="h-9 rounded-full px-3 text-xs transition-colors whitespace-nowrap shrink-0" @click="openModelPickerRow">Select Model</button>
                  </div>
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right">Subagent Model</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <div class="flex items-center gap-2 min-w-0">
                    <div class="relative flex-1 min-w-0">
                      <input type="text" v-model="subagentModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
                      <button v-if="subagentModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="subagentModel = ''"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
                    </div>
                    <button type="button" :disabled="!catalogModelCount" :class="!catalogModelCount ? 'lg-inset opacity-50 cursor-not-allowed' : 'lg-inset text-text-main hover:border-brand-500 cursor-pointer'" class="h-9 rounded-full px-3 text-xs transition-colors whitespace-nowrap shrink-0" @click="openSubagentPicker">Select Model</button>
                  </div>
                </div>

                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right pt-2">Additional Models</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline mt-2" style="font-size: 14px">arrow_forward</span>
                  <div class="flex flex-col gap-2 min-w-0">
                    <p class="text-xs text-text-muted">Profiles let you run Codex with different models via <code class="px-1 bg-black/5 dark:bg-white/5 rounded">codex -p &lt;name&gt;</code>.</p>
                    <div v-if="profiles.length" class="flex flex-col gap-1.5">
                      <div v-for="p in profiles" :key="p.name" class="group flex items-center justify-between gap-2 p-2.5 bg-surface/50 border border-border hover:border-border-hover rounded-lg transition-colors">
                        <div class="flex items-center gap-2.5 min-w-0">
                          <div class="size-6 flex items-center justify-center shrink-0 rounded bg-black/5 dark:bg-white/5 p-0.5"><ProviderIcon :provider-id="p.providerId" :size="18" :fallback-text="p.name.slice(0, 2).toUpperCase()" /></div>
                          <div class="min-w-0 flex flex-col">
                            <span class="font-medium text-xs text-text-main truncate">{{ p.name }}</span>
                            <span class="text-[11px] text-text-muted truncate font-mono">{{ p.model }}</span>
                          </div>
                        </div>
                        <div class="flex items-center gap-1 shrink-0">
                          <button type="button" :title="'Click to copy command'" :class="`flex items-center gap-1 px-2 py-1 rounded text-[11px] font-mono border transition-all ${copiedCommand === p.command ? 'bg-green-500/10 border-green-500/30 text-green-600 dark:text-green-400' : 'bg-surface border-border text-text-muted hover:text-text-main hover:border-brand-500/50 cursor-pointer'}`" @click="copyText(p.command, 'cmd')">
                            <span class="material-symbols-outlined text-[13px]">{{ copiedCommand === p.command ? "check" : "terminal" }}</span>
                            <span class="hidden md:inline">{{ p.command }}</span>
                            <span class="md:hidden">copy</span>
                          </button>
                          <button type="button" :aria-label="`Delete profile ${p.name}`" class="p-1 text-text-muted hover:text-red-500 rounded opacity-100 sm:opacity-0 sm:group-hover:opacity-100 transition-opacity" title="Delete model" @click="profiles = profiles.filter((x) => x.name !== p.name)">
                            <span class="material-symbols-outlined text-[15px]">close</span>
                          </button>
                        </div>
                      </div>
                    </div>
                    <div class="flex flex-wrap items-center gap-2">
                      <Button type="button" size="sm" variant="secondary" disabled title="Profil Codex asal disimpan via API — non-operasional di preview statis"><span class="material-symbols-outlined text-[14px] mr-1">add</span>Add</Button>
                    </div>
                  </div>
                </div>
        </div>
              <div class="flex flex-wrap items-center gap-2">
                <!-- ponytail: Apply/Reset asal memanggil API settings — disabled/no-op di slice statis. -->
                <Button variant="primary" size="md" disabled title="Apply belum tersedia di preview statis"><span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply</Button>
                <Button variant="secondary" size="md" disabled @click="noopServerAction"><span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset</Button>
                
                <Button variant="ghost" size="md" @click="showManual = true"><span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config</Button>
              </div>
      </div>
    </div>
  </Card>

  <!-- Manual Config (padanan lokal ManualConfigModal asal) -->
  <Modal :is-open="showManual" title="Codex CLI - Manual Configuration" size="xl" @close="showManual = false">
    <div class="flex flex-col gap-4">
      <div v-for="(cfg, i) in manualConfigs" :key="i" class="flex flex-col gap-2">
        <div class="flex items-center justify-between">
          <span class="text-sm font-medium text-text-main">{{ cfg.filename }}</span>
          <Button variant="ghost" size="sm" @click="copyManual(cfg.content, i)">
            <span class="material-symbols-outlined text-[14px] mr-1">{{ manualCopied === i ? "check" : "content_copy" }}</span>
            {{ manualCopied === i ? "Copied!" : "Copy" }}
          </Button>
        </div>
        <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre-wrap break-all max-h-60 overflow-y-auto border border-border">{{ cfg.content }}</pre>
      </div>
    </div>
  </Modal>

  <!-- Model picker (padanan lokal ModelSelectModal asal; daftar dari previewProviders/previewModels lokal) -->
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
            @click="pickPreviewModel(m)"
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
