<!-- ponytail: port 1:1 dari 9router cli-tools/components/GrokBuildToolCard.js. Status/Apply/Reset nyata ke /api/cli-tools/grok-build-settings (backend branch); subagentModels dipetakan seperti asal (contextWindow null karena caps katalog tidak diport di sini); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, onMounted, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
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
const modelModalOpen = ref(false);
const modelModalTitle = ref("Select Model");
const modelTarget = ref("");
const selectedApiKey = ref(previewApiKeys[0].key);
const customBaseUrl = ref("");
const showInstallGuide = ref(false);
const selectedModel = ref("");
const selectedModels = ref([]);
const copiedField = ref(null);

const message = ref(null);
const applying = ref(false);
const restoring = ref(false);
const liveStatus = ref(null);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/grok-build-settings", { credentials: "same-origin" });
    if (res.ok) liveStatus.value = await res.json().catch(() => null);
  } catch { /* preview lokal */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const mappedSubagents = {};
    for (const [id, model] of Object.entries(subagentModels.value || {})) {
      const m = (model || "").trim();
      if (m) mappedSubagents[id] = { model: m, contextWindow: null };
    }
    const res = await fetch("/api/cli-tools/grok-build-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: effectiveBaseUrl.value, apiKey: keyToUse.value, model: selectedModel.value, contextWindow: null, subagentModels: mappedSubagents }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Main and subagent models applied successfully!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to apply settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings" }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/grok-build-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}

const SUBAGENT_TYPES = [
  { id: "general-purpose", label: "General-purpose", help: "Implementation, testing, and full-capability delegated tasks" },
  { id: "explore", label: "Explore", help: "Read-only codebase research and investigation" },
  { id: "plan", label: "Plan", help: "Architecture and implementation planning" },
];
const subagentModels = ref({});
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


function copyText(text, id) {
  copy(text, id);
  copiedField.value = id;
  setTimeout(() => { copiedField.value = null; }, 2000);
}

function openModelPickerRow() { openModelPicker("model", "Select Model"); }
function clearModel() { selectedModel.value = ""; }
function handleModelPicked(value) {
  if (SUBAGENT_TYPES.some((t) => t.id === modelTarget.value)) { subagentModels.value[modelTarget.value] = value; return; }
  selectedModel.value = value;
}
const manualConfigs = computed(() => {
const mainModel = selectedModel.value || "provider/model-id";
const blocks = [
  `[models]\ndefault = "9router"`,
  `[model.9router]\nmodel = "${mainModel}"\nbase_url = "${effectiveBaseUrl.value}"\nname = "9Router"\ndescription = "Routed via 9Router gateway"\napi_backend = "chat_completions"\napi_key = "${keyToUse.value}"\ncontext_window = 200000`,
];
const mappings = [];
for (const type of SUBAGENT_TYPES) {
  const model = subagentModels.value[type.id]?.trim();
  if (!model) continue;
  const slot = `9router-${type.id}`;
  mappings.push(`${type.id} = "${slot}"`);
  blocks.push(`[model.${slot}]\nmodel = "${model}"\nbase_url = "${effectiveBaseUrl.value}"\nname = "9Router ${type.id}"\ndescription = "Routed via 9Router gateway"\napi_backend = "chat_completions"\napi_key = "${keyToUse.value}"\ncontext_window = 200000`);
}
if (mappings.length) blocks.splice(1, 0, `[subagents.models]\n${mappings.join("\n")}`);
return [{ filename: "~/.grok/config.toml", content: `${blocks.join("\n\n")}\n` }];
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
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Grok Build not detected locally</p>
              <p class="text-sm text-text-muted">Install via:</p><p class="text-sm text-text-muted"><code class="block mt-2 p-2 bg-black/20 rounded text-xs font-mono">curl -fsSL https://x.ai/cli/install.sh | bash</code></p><p class="text-sm text-text-muted">Manual configuration is still available if 9router is deployed on a remote server.</p>
            </div>
          </div>
          <div class="flex items-center gap-2 pl-9">
            <Button variant="secondary" size="sm" class="!bg-yellow-500/20 !border-yellow-500/40 !text-yellow-700 dark:!text-yellow-300 hover:!bg-yellow-500/30" @click="showManual = true">
              <span class="material-symbols-outlined text-[18px] mr-1">content_copy</span> Manual Config
            </Button>
          </div>
        </div>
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
                  <span class="text-xs font-medium text-text-muted sm:text-right">Default Model</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                  <div class="flex items-center gap-2 min-w-0">
                    <div class="relative flex-1 min-w-0">
                      <input type="text" v-model="selectedModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
                      <button v-if="selectedModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="selectedModel = ''"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
                    </div>
                    <button type="button" :disabled="!catalogModelCount" :class="!catalogModelCount ? 'lg-inset opacity-50 cursor-not-allowed' : 'lg-inset text-text-main hover:border-brand-500 cursor-pointer'" class="h-9 rounded-full px-3 text-xs transition-colors whitespace-nowrap shrink-0" @click="openModelPickerRow">Select</button>
                  </div>
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right pt-1">
                    <span class="material-symbols-outlined text-[16px] align-middle mr-1">account_tree</span>Subagent model overrides
                  </span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline mt-1" style="font-size: 14px">arrow_forward</span>
                  <div class="flex flex-col gap-2 min-w-0">
                    <div v-for="t in SUBAGENT_TYPES" :key="t.id" class="grid grid-cols-1 gap-1 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
                      <div class="sm:text-right">
                        <span class="text-xs font-semibold text-text-main">{{ t.label }}</span>
                        <p class="mt-0.5 text-[10px] leading-tight text-text-muted">{{ t.help }}</p>
                      </div>
                      <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                      <input type="text" :value="subagentModels[t.id] || ''" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" @input="subagentModels[t.id] = $event.target.value" />
                      <button type="button" class="h-9 rounded-full px-3 text-xs lg-inset text-text-main hover:border-brand-500 cursor-pointer whitespace-nowrap" @click="openModelPicker(t.id, 'Select Subagent Model')">Select</button>
                    </div>
                  </div>
                </div>
        </div>
              <div class="flex flex-wrap items-center gap-2">
                <!-- ponytail: Apply/Reset nyata POST/DELETE /api/cli-tools/grok-build-settings (seam 501 di backend; error server ditampilkan via message). -->

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
        <span>{{ message.text }}</span>
      </div>
                <Button variant="primary" size="md" :disabled="applying" @click="handleApply"><span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply</Button>
                <Button variant="secondary" size="md" :disabled="restoring" @click="handleReset"><span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset</Button>
                
                <Button variant="ghost" size="md" @click="showManual = true"><span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config</Button>
              </div>
      </div>
    </div>
  </Card>

  <!-- Manual Config (padanan lokal ManualConfigModal asal) -->
  <ManualConfigModal :is-open="showManual" title="Grok Build - Manual Configuration" :configs="manualConfigs" @close="showManual = false" />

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
