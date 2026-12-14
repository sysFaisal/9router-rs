<!-- ponytail: port visual 1:1 dari 9router cli-tools/components/CoworkToolCard.js. Status CLI lokal asal (fetch status/settings) tidak dipanggil di slice statis ini — tahap "installed" dirender statis; tombol Apply/Reset server dibuat disabled (handler no-op) agar tidak pura-pura sukses. Manual Config + copy ke clipboard lokal dipertahankan. Shared ModelSelectModal/ManualConfigModal belum terport Vue -> dirender lokal setara di file ini. -->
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

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const plugins = ref([]);
const customPlugins = ref([]);
const exaEnabled = ref(false);
const browserEnabled = ref(false);
const marketplaceOpen = ref(false);
const addMcpOpen = ref(false);
const addMcpName = ref("");
const addMcpUrl = ref("");
const previewPlugins = [
  { name: "exa", title: "Exa", toolNames: ["web_search", "web_fetch"] },
  { name: "browsermcp", title: "Browser MCP", toolNames: ["browser_navigate", "browser_snapshot"] },
];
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
  if (modelTarget.value === "__list__") {
    if (!selectedModels.value.includes(value)) selectedModels.value = [...selectedModels.value, value];
    return;
  }
  selectedModel.value = value;
}
function addPlugin(p) {
  if (!plugins.value.some((x) => x.name === p.name)) plugins.value = [...plugins.value, p];
}
function openAddMcp() { addMcpName.value = ""; addMcpUrl.value = ""; addMcpOpen.value = true; }
function submitAddMcp() {
  const name = addMcpName.value.trim().replace(/\s+/g, "-").toLowerCase();
  if (!name || !addMcpUrl.value.trim()) return;
  customPlugins.value = [...customPlugins.value.filter((x) => x.name !== name), { name, url: addMcpUrl.value.trim(), custom: true }];
  addMcpOpen.value = false;
}
const manualConfigs = computed(() => {
const modelsToShow = selectedModels.value.length > 0 ? selectedModels.value : ["provider/model-id"];
return [{
  filename: "~/Library/Application Support/Claude-3p/configLibrary/<appliedId>.json",
  content: JSON.stringify({ inferenceProvider: "gateway", inferenceGatewayBaseUrl: effectiveBaseUrl.value || "https://your-public-host/v1", inferenceGatewayApiKey: keyToUse.value, inferenceModels: modelsToShow.map((name) => ({ name })) }, null, 2),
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
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Claude Desktop (Cowork mode) not detected</p>
              <p class="text-sm text-text-muted">Manual configuration is still available if 9router is deployed on a remote server.</p>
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
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
                  <span class="text-xs font-medium text-text-muted sm:text-right pt-2">Models</span>
                  <span class="material-symbols-outlined hidden text-text-muted sm:inline mt-2" style="font-size: 14px">arrow_forward</span>
                  <div class="flex flex-col gap-2 min-w-0">
                    <div v-if="selectedModels.length" class="flex flex-col gap-1.5">
                      <div v-for="m in selectedModels" :key="m" class="flex items-center gap-2 rounded-full px-3 h-9 lg-inset text-xs text-text-main min-w-0">
                        <span class="truncate flex-1">{{ m }}</span>
                        <button type="button" class="text-text-muted hover:text-red-500 shrink-0" title="Remove" @click="removeListModel(m)"><span class="material-symbols-outlined text-[16px]">close</span></button>
                      </div>
                    </div>
                    <div v-else class="h-9 rounded-full px-3 text-xs text-text-muted lg-inset flex items-center">{{ 'No models selected' }}</div>
                    
                    <div class="flex flex-wrap items-center gap-2">
                      <Button type="button" size="sm" variant="secondary" @click="openModelPicker('__list__', 'Select Model')"><span class="material-symbols-outlined text-[14px] mr-1">add</span>Add Model</Button>
                      <button type="button" disabled title="Combo asal dibuat via API — non-operasional di preview statis" class="shrink-0 px-2 py-1.5 rounded border text-xs whitespace-nowrap opacity-50 cursor-not-allowed border-border">+ Combo</button>
                      <button v-if="selectedModels.length" type="button" class="text-xs text-text-muted hover:text-red-500 ml-auto" @click="selectedModels = []">Clear all</button>
                    </div>
                  </div>
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
                  <span class="text-sm font-semibold text-text-main text-right pt-2">MCP</span>
                  <span class="material-symbols-outlined text-text-muted text-[14px] mt-2">arrow_forward</span>
                  <div class="flex-1 flex flex-col gap-1 min-w-0">
                    <div v-for="p in plugins.filter((x) => x.name !== 'exa')" :key="p.name" class="flex items-center gap-2 px-2 py-1 bg-surface rounded border border-border">
                      <span class="text-xs font-medium min-w-0 truncate flex-shrink-0">{{ p.title || p.name }}</span>
                      <span v-if="p.oauth" class="text-[8px] text-amber-700 shrink-0">OAuth</span>
                      <div class="flex-1 flex flex-wrap gap-1 overflow-hidden" style="max-height: 1.5rem">
                        <span v-for="t in (p.toolNames || []).slice(0, 6)" :key="t" class="text-[9px] px-1 py-0.5 rounded bg-black/5 dark:bg-white/5 text-text-muted whitespace-nowrap">{{ t }}</span>
                        <span v-if="(p.toolNames || []).length > 6" class="text-[9px] px-1 py-0.5 rounded bg-black/5 dark:bg-white/5 text-text-muted whitespace-nowrap">+{{ p.toolNames.length - 6 }}</span>
                      </div>
                      <button type="button" class="shrink-0 hover:text-red-500 ml-auto" @click="plugins = plugins.filter((x) => x.name !== p.name)"><span class="material-symbols-outlined text-[12px]">close</span></button>
                    </div>
                    <div v-for="p in customPlugins" :key="p.name" class="flex items-center gap-2 px-2 py-1 bg-surface rounded border border-border">
                      <span class="text-xs font-medium min-w-0 truncate flex-shrink-0">{{ p.name }}</span>
                      <span class="text-[8px] px-1 py-0.5 rounded bg-blue-500/10 text-blue-500 shrink-0">custom</span>
                      <span class="flex-1 text-[9px] text-text-muted truncate">{{ p.url }}</span>
                      <button type="button" class="shrink-0 hover:text-red-500 ml-auto" @click="customPlugins = customPlugins.filter((x) => x.name !== p.name)"><span class="material-symbols-outlined text-[12px]">close</span></button>
                    </div>
                    <div v-if="plugins.filter((x) => x.name !== 'exa').length === 0 && customPlugins.length === 0" class="h-9 rounded-full px-3 text-xs text-text-muted lg-inset flex items-center">No MCPs added</div>
                    <div class="flex items-center gap-2 mt-0.5">
                      <button type="button" class="h-9 rounded-full px-3 border text-xs bg-primary/10 border-primary/40 text-primary hover:bg-primary/20 cursor-pointer whitespace-nowrap" @click="marketplaceOpen = true">+ Browse</button>
                      <button type="button" class="h-9 rounded-full px-3 border text-xs lg-inset text-text-muted hover:border-primary hover:text-primary cursor-pointer whitespace-nowrap" @click="openAddMcp">+ Custom</button>
                      <a href="https://mcp.so" target="_blank" rel="noopener noreferrer" class="text-[10px] text-text-muted hover:text-primary underline ml-auto">Find MCPs →</a>
                    </div>
                  </div>
                </div>
                <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-start sm:gap-2">
                  <span class="text-sm font-semibold text-text-main text-right pt-1">Tools</span>
                  <span class="material-symbols-outlined text-text-muted text-[14px] mt-1.5">arrow_forward</span>
                  <div class="flex-1 flex flex-col gap-1.5 min-w-0">
                    <label class="flex items-start gap-2 cursor-pointer px-2 py-1.5 bg-surface rounded border border-border">
                      <input type="checkbox" v-model="exaEnabled" class="mt-0.5" />
                      <div class="flex-1 min-w-0">
                        <div class="text-xs font-medium">Web Search &amp; Fetch (Exa)</div>
                        <p class="text-[10px] text-text-muted leading-snug">Replaces built-in WebSearch/WebFetch. Auto-strips duplicates from tool list.</p>
                      </div>
                    </label>
                    <label class="flex items-start gap-2 cursor-pointer px-2 py-1.5 bg-surface rounded border border-border">
                      <input type="checkbox" v-model="browserEnabled" class="mt-0.5" />
                      <div class="flex-1 min-w-0">
                        <div class="text-xs font-medium">Browser Control (Browser MCP)</div>
                        <p class="text-[10px] text-text-muted leading-snug">Controls your running Chrome. Auto-strips Cowork's built-in browser tools. <a href="https://chromewebstore.google.com/" target="_blank" rel="noopener noreferrer" class="text-primary underline">Install Chrome extension</a></p>
                      </div>
                    </label>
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
  <Modal :is-open="showManual" title="Claude Cowork - Manual Configuration" size="xl" @close="showManual = false">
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

  <!-- MCP marketplace (padanan lokal McpMarketplaceModal asal) -->
  <Modal :is-open="marketplaceOpen" title="MCP Marketplace" size="lg" @close="marketplaceOpen = false">
    <div class="flex flex-col gap-2">
      <div v-for="p in previewPlugins" :key="p.name" class="flex items-center gap-2 px-3 py-2 bg-surface rounded border border-border">
        <div class="flex-1 min-w-0">
          <span class="text-xs font-medium">{{ p.title }}</span>
          <div class="flex flex-wrap gap-1 mt-0.5">
            <span v-for="t in p.toolNames" :key="t" class="text-[9px] px-1 py-0.5 rounded bg-black/5 dark:bg-white/5 text-text-muted">{{ t }}</span>
          </div>
        </div>
        <button type="button" class="h-8 rounded-full px-3 text-xs bg-primary/10 border border-primary/40 text-primary hover:bg-primary/20 cursor-pointer whitespace-nowrap" @click="addPlugin(p)">Add</button>
      </div>
    </div>
  </Modal>

  <!-- Add custom MCP (padanan lokal Modal asal) -->
  <Modal :is-open="addMcpOpen" title="Add Custom MCP" size="sm" @close="addMcpOpen = false">
    <div class="flex flex-col gap-4">
      <div class="flex flex-col gap-1.5">
        <label class="text-sm font-medium text-text-main">Name</label>
        <input v-model="addMcpName" type="text" placeholder="my-mcp" class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
      </div>
      <div class="flex flex-col gap-1.5">
        <label class="text-sm font-medium text-text-main">URL</label>
        <input v-model="addMcpUrl" type="text" placeholder="https://mcp.example.com/sse" class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset placeholder-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
      </div>
      <div class="flex items-center justify-end gap-2">
        <Button variant="ghost" @click="addMcpOpen = false">Cancel</Button>
        <Button variant="primary" :disabled="!addMcpName.trim() || !addMcpUrl.trim()" @click="submitAddMcp">Add</Button>
      </div>
    </div>
  </Modal>
</template>
