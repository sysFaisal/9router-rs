<!-- ponytail: port 1:1 dari 9router cli-tools/components/ClaudeToolCard.js. Status/Apply/Reset nyata ke /api/cli-tools/claude-settings (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
<script setup>
import { computed, ref, onMounted, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import ManualConfigModal from "@/shared/components/ManualConfigModal.vue";
import Tooltip from "@/shared/components/Tooltip.vue";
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
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewClaudeStatus = {
  installed: true,
  has9Router: true,
  hasBackup: true,
  exaMcpEnabled: false,
  settings: {
    env: {
      ANTHROPIC_BASE_URL: "http://127.0.0.1:20128/v1",
      ANTHROPIC_AUTH_TOKEN: "sk_9router",
      ANTHROPIC_DEFAULT_FABLE_MODEL: "cc/claude-fable-5",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "cc/claude-opus-5",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "cc/claude-sonnet-5",
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "cc/claude-haiku-4-5-20251001",
    },
  },
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCloudUrl = "";

const CONTEXT_OPTIONS = [
  { label: "Default", value: "" },
  { label: "200K", value: "198000" },
  { label: "300K", value: "298000" },
  { label: "500K", value: "498000" },
  { label: "700K", value: "698000" },
];

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  hasActiveProviders: { type: Boolean, default: false },
  cloudEnabled: { type: Boolean, default: false },
  cloudUrl: { type: String, default: "" },
  initialStatus: { type: Object, default: null },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
  modelMappings: { type: Object, default: () => ({}) },
});

const emit = defineEmits(["toggle", "modelMappingChange"]);

const showManual = ref(false);
const modelModalOpen = ref(false);
const currentEditingAlias = ref("");
const selectedApiKey = ref("");
const customBaseUrl = ref("");
const showInstallGuide = ref(false);
const checkingClaude = ref(false);
const claudeStatus = computed(() => liveStatus.value || props.initialStatus || previewClaudeStatus);

const message = ref(null);
const applying = ref(false);
const restoring = ref(false);
const liveStatus = ref(null);
async function checkStatus() {
  try {
    const res = await fetch("/api/cli-tools/claude-settings", { credentials: "same-origin" });
    if (res.ok) {
      const data = await res.json().catch(() => null);
      if (data) { liveStatus.value = data; exaMcpEnabled.value = !!data.exaMcpEnabled; }
    }
  } catch { /* preview lokal */ }
}
onMounted(checkStatus);
watch(() => props.isExpanded, (v) => { if (v) checkStatus(); });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const env = { ANTHROPIC_BASE_URL: effectiveBaseUrl.value };
    if (keyToUse.value && keyToUse.value !== "<API_KEY_FROM_DASHBOARD>") env.ANTHROPIC_AUTH_TOKEN = keyToUse.value;
    if (autoCompactWindow.value) env.CLAUDE_CODE_AUTO_COMPACT_WINDOW = autoCompactWindow.value;
    const res = await fetch("/api/cli-tools/claude-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ env, exaMcpEnabled: exaMcpEnabled.value, autoCompactWindow: autoCompactWindow.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings applied successfully!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to apply settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings" }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/claude-settings", { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset successfully!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
const ccFilterNaming = ref(false);
const exaMcpEnabled = ref(false);
const autoCompactWindow = ref("");
const oneMContext = ref(false);
// ponytail: static preview; salinan defaultModels Claude berasal dari CLI_TOOLS, mapping awal dari previewClaudeStatus (asal: env settings.json).
const localMappings = ref({});

const { copy } = useCopyToClipboard();

function seedFromStatus() {
  const env = claudeStatus.value?.settings?.env || {};
  (props.tool.defaultModels || []).forEach((model) => {
    if (!model.envKey) return;
    const value = env[model.envKey] || model.defaultValue || "";
    if (value) localMappings.value = { ...localMappings.value, [model.alias]: value };
  });
  if (env.ANTHROPIC_AUTH_TOKEN) selectedApiKey.value = env.ANTHROPIC_AUTH_TOKEN;
  exaMcpEnabled.value = !!claudeStatus.value?.exaMcpEnabled;
  autoCompactWindow.value = env.CLAUDE_CODE_AUTO_COMPACT_WINDOW || "";
  oneMContext.value = (props.tool.defaultModels || []).some((model) =>
    String(env[model.envKey] || "").endsWith("[1m]"),
  );
}
seedFromStatus();
if (!selectedApiKey.value) {
  selectedApiKey.value = props.apiKeys?.[0]?.key ?? previewApiKeys[0].key;
}

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const keyToUse = computed(() =>
  selectedApiKey.value?.trim() ? selectedApiKey.value : !props.cloudEnabled ? "sk_9router" : "<API_KEY_FROM_DASHBOARD>",
);
const effectiveBaseUrl = computed(() => {
  const url = (customBaseUrl.value || `${props.baseUrl}/v1`).replace(/\/+$/, "");
  return url.endsWith("/v1") ? url : `${url}/v1`;
});
const displayBaseUrl = computed(() => `${effectiveBaseUrl.value}`);
const catalogModelCount = computed(() => previewModels.length);
const currentBaseUrl = computed(() => claudeStatus.value?.settings?.env?.ANTHROPIC_BASE_URL || "");
const effectiveCloudUrl = computed(() => props.cloudUrl || previewCloudUrl);
const configStatus = computed(() => {
  if (!claudeStatus.value?.installed) return null;
  const url = claudeStatus.value?.settings?.env?.ANTHROPIC_BASE_URL;
  if (!url) return "not_configured";
  return matchKnownEndpoint(url, {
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

function getMapping(alias) {
  return localMappings.value[alias] ?? props.modelMappings?.[alias] ?? "";
}
function setMapping(alias, value) {
  localMappings.value = { ...localMappings.value, [alias]: value };
  emit("modelMappingChange", alias, value);
}
function stripMarker(value) {
  return (value || "").replace(/\[1m\]$/, "");
}
function withMarker(value, enabled) {
  const m = stripMarker(value);
  return enabled ? `${m}[1m]` : m;
}
function handleOneMContextToggle(enabled) {
  oneMContext.value = enabled;
  (props.tool.defaultModels || []).forEach((model) => {
    const current = getMapping(model.alias);
    if (current) setMapping(model.alias, withMarker(current, enabled));
  });
}

// ponytail: Toggle Filter Naming asal mem-PATCH /api/settings — dibuat state lokal di slice statis.
function handleCcFilterNamingToggle(event) {
  ccFilterNaming.value = event.target.checked;
}


function openModelPicker(alias) {
  currentEditingAlias.value = alias;
  modelModalOpen.value = true;
}
function pickPreviewModel(model) {
  if (currentEditingAlias.value) setMapping(currentEditingAlias.value, model.value);
  modelModalOpen.value = false;
}

const manualConfigs = computed(() => {
  const env = { ANTHROPIC_BASE_URL: effectiveBaseUrl.value, ANTHROPIC_AUTH_TOKEN: keyToUse.value };
  (props.tool.defaultModels || []).forEach((model) => {
    const targetModel = getMapping(model.alias);
    if (targetModel && model.envKey) env[model.envKey] = targetModel;
  });
  if (autoCompactWindow.value) env.CLAUDE_CODE_AUTO_COMPACT_WINDOW = autoCompactWindow.value;
  return [{ filename: "~/.claude/settings.json", content: JSON.stringify({ hasCompletedOnboarding: true, env }, null, 2) }];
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
      <div v-if="checkingClaude" class="flex items-center gap-2 text-text-muted">
        <span class="material-symbols-outlined animate-spin">progress_activity</span>
        <span>Checking Claude CLI...</span>
      </div>

      <div v-if="!checkingClaude && claudeStatus && !claudeStatus.installed" class="flex flex-col gap-4">
        <div class="flex flex-col gap-3 p-4 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-yellow-500">warning</span>
            <div class="flex-1">
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Claude CLI not detected locally</p>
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
          <div class="space-y-3 text-sm">
            <div>
              <p class="text-text-muted mb-1">macOS / Linux / Windows:</p>
              <code class="block px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs">npm install -g @anthropic-ai/claude-code</code>
            </div>
            <p class="text-text-muted">After installation, run <code class="px-1 bg-black/5 dark:bg-white/5 rounded">claude</code> to verify.</p>
          </div>
        </div>
      </div>

      <template v-if="!checkingClaude && claudeStatus?.installed">
        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect
              :value="customBaseUrl || displayBaseUrl"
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
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="props.cloudEnabled" />
          </div>
          <div v-for="model in (tool.defaultModels || [])" :key="model.alias" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">{{ model.name }}</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="flex items-center gap-2 min-w-0">
              <div class="relative flex-1 min-w-0">
                <input type="text" :value="getMapping(model.alias)" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" @input="setMapping(model.alias, $event.target.value)" />
                <button v-if="getMapping(model.alias)" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="setMapping(model.alias, '')"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
              </div>
              <button type="button" :disabled="!hasProvidersForPicker" :class="!hasProvidersForPicker ? 'lg-inset opacity-50 cursor-not-allowed' : 'lg-inset text-text-main hover:border-brand-500 cursor-pointer'" class="h-9 rounded-full px-3 text-xs transition-colors whitespace-nowrap shrink-0" @click="openModelPicker(model.alias)">Select</button>
            </div>
          </div>
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Auto-compact</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <select v-model="autoCompactWindow" class="h-9 w-full min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25">
              <option v-for="opt in CONTEXT_OPTIONS" :key="opt.label" :value="opt.value">{{ opt.label }}</option>
            </select>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-1.5 sm:grid sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">1M context</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <label class="flex items-center gap-1.5 cursor-pointer select-none">
              <input type="checkbox" :checked="oneMContext" class="w-3.5 h-3.5 accent-primary cursor-pointer shrink-0" @change="handleOneMContextToggle($event.target.checked)" />
              <span class="text-xs text-text-muted">Append [1m] to the model name</span>
              <Tooltip text="Claude Code otherwise assumes a 200K window, which clamps the auto-compact window above. Applied to every mapped model — only enable it for models that really accept 1M."><span class="material-symbols-outlined text-text-muted cursor-help" style="font-size: 14px">info</span></Tooltip>
            </label>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-1.5 sm:grid sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Filter naming</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <label class="flex items-center gap-1.5 cursor-pointer select-none">
              <input type="checkbox" :checked="ccFilterNaming" class="w-3.5 h-3.5 accent-primary cursor-pointer shrink-0" @change="handleCcFilterNamingToggle" />
              <span class="text-xs text-text-muted">Filter naming requests</span>
              <Tooltip text="Intercepts Claude Code's topic-naming requests and returns a fake response locally, saving API tokens."><span class="material-symbols-outlined text-text-muted cursor-help" style="font-size: 14px">info</span></Tooltip>
            </label>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-1.5 sm:grid sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Web Search</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <label class="flex items-center gap-1.5 cursor-pointer select-none">
              <input type="checkbox" v-model="exaMcpEnabled" class="w-3.5 h-3.5 accent-primary cursor-pointer shrink-0" />
              <span class="text-xs text-text-muted">Exa MCP</span>
              <Tooltip text="Injects Exa MCP into ~/.claude.json so non-Claude models gain web search. Restart Claude Code after Apply."><span class="material-symbols-outlined text-text-muted cursor-help" style="font-size: 14px">info</span></Tooltip>
            </label>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <!-- ponytail: Apply/Reset nyata memanggil API settings (handler handleApply/handleReset); error server ditampilkan via message. -->

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
        <span>{{ message.text }}</span>
      </div>
          <Button variant="primary" size="md" :disabled="!hasActiveProviders" @click="handleApply"><span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply</Button>
          <Button variant="secondary" size="md" :disabled="!claudeStatus?.has9Router" @click="handleReset"><span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset</Button>
          <Button variant="ghost" size="md" @click="showManual = true"><span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config</Button>
        </div>
      </template>
    </div>
  </Card>

  <ManualConfigModal :is-open="showManual" title="Claude CLI - Manual Configuration" :configs="manualConfigs" @close="showManual = false" />

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modelModalOpen" :title="`Select model for ${currentEditingAlias}`" size="lg" @close="modelModalOpen = false">
    <div class="flex flex-col gap-3">
      <div v-for="group in modelGroups" :key="group.provider" class="rounded-[16px] border border-border bg-surface-2 p-2">
        <div class="flex items-center gap-2 px-2 py-1.5">
          <ProviderIcon :provider-id="group.provider" :size="18" :fallback-text="group.provider.slice(0, 2).toUpperCase()" />
          <span class="text-sm font-semibold text-text-main">{{ group.name }}</span>
        </div>
        <div class="grid gap-1.5 sm:grid-cols-2">
          <button
            v-for="m in group.models"
            :key="m.value"
            type="button"
            :class="`rounded-[12px] border px-3 py-2 text-left text-xs transition ${getMapping(currentEditingAlias) === m.value ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border bg-surface-2 text-text-main hover:bg-surface-3'}`"
            @click="pickPreviewModel(m)"
          >
            <span class="flex items-center gap-1">
              <span v-if="getMapping(currentEditingAlias) === m.value" class="material-symbols-outlined text-[12px]">check</span>
              <span class="min-w-0 flex-1">
                <span class="block truncate font-medium">{{ m.label }}</span>
                <span class="block truncate text-[11px] text-text-muted">{{ m.value }}</span>
              </span>
            </span>
          </button>
        </div>
      </div>
      <p v-if="previewModels.length === 0" class="text-xs text-text-muted">No models available.</p>
    </div>
  </Modal>
</template>
