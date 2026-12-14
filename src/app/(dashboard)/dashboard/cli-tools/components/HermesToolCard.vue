<!-- ponytail: port 1:1 dari 9router cli-tools/components/HermesToolCard.js. Status/Apply/ApplyAll/Reset nyata ke /api/cli-tools/hermes-settings + /api/cli-tools/hermes-profiles (backend branch); error server ditampilkan apa adanya. SECURITY: apiKey hanya ke route lokal, tidak di-log. -->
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
import { CLI_TOOLS } from "../cliToolsData.vue";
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
  has9Router: true,
  has9RouterStt: false,
  settings: {
    model: { default: previewModels[0].value, base_url: "http://127.0.0.1:20128/v1" },
    delegation: { model: "" },
    auxiliary: {},
    stt: { model: "" },
  },
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProfiles = [
  { name: "default", displayName: "default", command: "hermes", isDefault: true, has9Router: true, baseUrl: "http://127.0.0.1:20128/v1" },
  { name: "work", displayName: "work", command: "hermes --profile work", isDefault: false, has9Router: false, baseUrl: "https://openrouter.ai/api/v1" },
];

const HERMES_ROLES = CLI_TOOLS.hermes?.roles || [];

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  onToggle: { type: Function, default: null },
  baseUrl: { type: String, default: "http://localhost:20128" },
  hasActiveProviders: { type: Boolean, default: false },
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

const hermesStatus = ref(props.initialStatus || previewStatus);

async function checkStatus() {
  try {
    const res = await fetch(`/api/cli-tools/hermes-settings?profile=${encodeURIComponent(activeProfile.value || "default")}`, { credentials: "same-origin" });
    if (res.ok) hermesStatus.value = await res.json().catch(() => hermesStatus.value);
  } catch { /* preview lokal */ }
}
async function fetchProfiles() {
  try {
    const res = await fetch("/api/cli-tools/hermes-profiles", { credentials: "same-origin" });
    if (res.ok) {
      const data = await res.json().catch(() => ({}));
      if (Array.isArray(data?.profiles)) profiles.value = data.profiles.map((x) => (typeof x === "string" ? x : x.name || x.id)).filter(Boolean);
    }
  } catch { /* preview lokal */ }
}
onMounted(() => { checkStatus(); fetchProfiles(); });
watch(() => props.isExpanded, (v) => { if (v) { checkStatus(); fetchProfiles(); } });
async function handleApply() {
  applying.value = true; message.value = null;
  try {
    const selections = [{ role: "default", model: selectedModel.value },
      ...Object.entries(roleModels.value || {}).filter(([, mo]) => (mo || "").trim()).map(([role, mo]) => ({ role, model: mo.trim() }))];
    const res = await fetch("/api/cli-tools/hermes-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ profile: activeProfile.value, baseUrl: effectiveBaseUrl.value, apiKey: keyToUse.value, selections, audio: { enabled: audioEnabled.value, model: sttModel.value.trim() } }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings applied!" }; checkStatus(); fetchProfiles(); }
    else message.value = { type: "error", text: data.error || "Failed to apply settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply settings" }; }
  finally { applying.value = false; }
}
async function handleApplyAll() {
  applying.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/hermes-settings", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ applyToAll: true, baseUrl: effectiveBaseUrl.value, apiKey: keyToUse.value, model: selectedModel.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Applied to all profiles!" }; checkStatus(); fetchProfiles(); }
    else message.value = { type: "error", text: data.error || "Failed to apply to all profiles" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to apply to all profiles" }; }
  finally { applying.value = false; }
}
async function handleReset() {
  restoring.value = true; message.value = null;
  try {
    const res = await fetch(`/api/cli-tools/hermes-settings?profile=${encodeURIComponent(activeProfile.value || "default")}`, { method: "DELETE", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { message.value = { type: "success", text: data.message || "Settings reset!" }; checkStatus(); }
    else message.value = { type: "error", text: data.error || "Failed to reset settings" };
  } catch (e) { message.value = { type: "error", text: e?.message || "Failed to reset settings" }; }
  finally { restoring.value = false; }
}
const message = ref(null);
const applying = ref(false);
const restoring = ref(false);
const showManual = ref(false);
const modelModalOpen = ref(false);
const modelModalTitle = ref("Select Model for Hermes Agent");
const modelTarget = ref("default");
const customBaseUrl = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || previewApiKeys[0].key);
const selectedModel = ref("");
const roleModels = ref({});
const profiles = ref(previewProfiles.map((p) => ({ ...p })));
const activeProfile = ref("default");
const copiedCommand = ref("");
const audioEnabled = ref(false);
const sttModel = ref("");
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
    if (value) hermesStatus.value = value;
  },
);
watch(
  hermesStatus,
  (status) => {
    if (!status?.installed) return;
    const cfg = status.settings?.model;
    selectedModel.value = cfg?.default || "";
    const initial = {};
    if (status.settings?.delegation?.model) initial.delegation = status.settings.delegation.model;
    for (const [role, rcfg] of Object.entries(status.settings?.auxiliary || {})) {
      if (rcfg?.model) initial[role] = rcfg.model;
    }
    roleModels.value = initial;
    audioEnabled.value = !!status.has9RouterStt;
    sttModel.value = status.has9RouterStt ? status.settings?.stt?.model || "" : "";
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
const currentBaseUrl = computed(() => hermesStatus.value?.settings?.model?.base_url || "");
const isInstalled = computed(() => hermesStatus.value?.installed === true);
const configStatus = computed(() => {
  if (!hermesStatus.value?.installed) return null;
  const cfg = hermesStatus.value.settings?.model;
  if (!cfg?.base_url) return "not_configured";
  if (matchKnownEndpoint(cfg.base_url, { tunnelPublicUrl: props.tunnelPublicUrl, tailscaleUrl: props.tailscaleUrl })) return "configured";
  return "other";
});
const STATUS_DOT = {
  configured: "bg-green-500",
  other: "bg-blue-500",
  not_configured: "bg-yellow-500",
};
const STATUS_LABEL = {
  configured: "Connected",
  other: "Other endpoint",
  not_configured: "Not configured",
};
function profileStatus(p) {
  if (p.has9Router || (p.baseUrl && matchKnownEndpoint(p.baseUrl, { tunnelPublicUrl: props.tunnelPublicUrl, tailscaleUrl: props.tailscaleUrl }))) return "configured";
  if (p.baseUrl) return "other";
  return "not_configured";
}
const activeProfileCommand = computed(() => profiles.value.find((p) => p.name === activeProfile.value)?.command || "hermes");
const canApply = computed(() => !!(selectedModel.value && !(audioEnabled.value && !sttModel.value.trim())));


function handleToggle() {
  if (typeof props.onToggle === "function") props.onToggle();
  else emit("toggle");
}
function openModelPicker(target, title) {
  modelTarget.value = target;
  modelModalTitle.value = title;
  modelModalOpen.value = true;
}
function openDefaultPicker() {
  openModelPicker("default", "Select Model for Hermes Agent");
}
function openSttPicker() {
  openModelPicker("stt", "Select STT Model — audio transcription via 9router");
}
function openRolePicker(role) {
  openModelPicker(role.id, `Select Model for Hermes Agent — ${role.label}`);
}
function handleModelSelect(model) {
  if (modelTarget.value === "stt") {
    sttModel.value = model.value;
  } else if (modelTarget.value === "default") {
    selectedModel.value = model.value;
  } else {
    roleModels.value = { ...roleModels.value, [modelTarget.value]: model.value };
  }
  modelModalOpen.value = false;
}
function selectProfile(name) {
  if (name === activeProfile.value) return;
  activeProfile.value = name;
  customBaseUrl.value = "";
  audioEnabled.value = false;
  sttModel.value = "";
}
function copyCommand(cmd) {
  copy(cmd, "command");
  copiedCommand.value = cmd;
  setTimeout(() => { copiedCommand.value = ""; }, 2000);
}

const manualConfigs = computed(() => {
  const base = effectiveBaseUrl.value;
  const homeDir = activeProfile.value === "default" ? "~/.hermes" : `~/.hermes/profiles/${activeProfile.value}`;
  const runHint = activeProfileCommand.value;
  let yamlContent = `# Run this profile: ${runHint}\nmodel:\n  default: "${selectedModel.value || "provider/model-id"}"\n  provider: "custom"\n  base_url: "${base}"\n  api_key: \${OPENAI_API_KEY}\n`;
  if (roleModels.value.delegation?.trim()) {
    yamlContent += `delegation:\n  model: "${roleModels.value.delegation.trim()}"\n  provider: "custom"\n  base_url: "${base}"\n  api_key: \${OPENAI_API_KEY}\n`;
  }
  const auxRoles = Object.entries(roleModels.value).filter(([role, model]) => role !== "delegation" && model?.trim());
  if (auxRoles.length > 0) {
    yamlContent += `auxiliary:\n${auxRoles.map(([role, model]) => `  ${role}:\n    provider: "custom"\n    model: "${model.trim()}"\n    base_url: "${base}"\n    api_key: \${OPENAI_API_KEY}\n`).join("")}`;
  }
  if (audioEnabled.value && sttModel.value.trim()) {
    yamlContent += `stt:\n  enabled: true\n  provider: "openai"\n  openai:\n    model: "${sttModel.value.trim()}"\n    base_url: "${base}"\n    api_key: \${OPENAI_API_KEY}\n`;
  }
  const envContent = `OPENAI_API_KEY=${keyToUse.value}\n`;
  return [
    { filename: `${homeDir}/config.yaml`, content: yamlContent },
    { filename: `${homeDir}/.env`, content: envContent },
  ];
});
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="handleToggle">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img src="/providers/hermes.png" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" sizes="32px" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
        </div>
        <div class="min-w-0">
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <h3 class="font-medium text-sm">{{ tool.name }}</h3>
            <span v-if="configStatus === 'configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-green-500/10 text-green-600 dark:text-green-400 rounded-full">Connected</span>
            <span v-else-if="configStatus === 'not_configured'" class="px-1.5 py-0.5 text-[10px] font-medium bg-yellow-500/10 text-yellow-600 dark:text-yellow-400 rounded-full">Not configured</span>
            <span v-else-if="configStatus === 'other'" class="px-1.5 py-0.5 text-[10px] font-medium bg-blue-500/10 text-blue-600 dark:text-blue-400 rounded-full">Other</span>
            <span v-if="activeProfile !== 'default'" class="px-1.5 py-0.5 text-[10px] font-medium bg-brand-500/10 text-primary rounded-full font-mono" title="Hermes profile shown below">{{ activeProfile }}</span>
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
              <p class="font-medium text-yellow-600 dark:text-yellow-400">Hermes Agent not detected locally</p>
              <p class="text-sm text-text-muted">Install: curl -fsSL https://raw.githubusercontent.com/NousResearch/hermes-agent/main/scripts/install.sh | bash</p>
            </div>
          </div>
          <div class="flex flex-col sm:flex-row sm:items-center gap-2 pl-0 sm:pl-9">
            <Button variant="secondary" size="sm" class="w-full sm:w-auto !bg-yellow-500/20 !border-yellow-500/40 !text-yellow-700 dark:!text-yellow-300 hover:!bg-yellow-500/30" @click="showManual = true">
              <span class="material-symbols-outlined text-[18px] mr-1">content_copy</span>
              Manual Config
            </Button>
          </div>
        </div>
      </div>

      <div v-if="isInstalled" class="contents">
        <div v-if="profiles.length > 1" class="flex flex-col gap-1.5">
          <div class="flex flex-wrap items-center gap-1.5">
            <span class="text-xs font-semibold text-text-main mr-1">Profile</span>
            <button
              v-for="p in profiles"
              :key="p.name"
              type="button"
              :title="p.isDefault ? `Default profile — ${STATUS_LABEL[profileStatus(p)]}` : `${p.command} — ${STATUS_LABEL[profileStatus(p)]}`"
              :class="`flex items-center gap-1.5 h-9 rounded-full px-3 border text-xs transition-colors ${p.name === activeProfile ? 'border-brand-500 bg-brand-500/10 text-primary cursor-pointer' : 'bg-surface border-border text-text-muted hover:text-text-main hover:border-border-hover cursor-pointer'}`"
              @click="selectProfile(p.name)"
            >
              <span :class="`size-1.5 rounded-full shrink-0 ${STATUS_DOT[profileStatus(p)]}`" />
              <span class="font-medium">{{ p.displayName || p.name }}</span>
              <span v-if="p.displayName && !p.isDefault" class="font-mono text-[10px] opacity-60">{{ p.name }}</span>
            </button>
          </div>
          <div class="flex items-center gap-2 text-xs text-text-muted">
            <span class="material-symbols-outlined text-[14px]">terminal</span>
            <code class="px-1.5 py-0.5 bg-surface/60 rounded font-mono text-[11px]">{{ activeProfileCommand }}</code>
            <button
              type="button"
              class="p-0.5 rounded transition-colors"
              :class="copiedCommand === activeProfileCommand ? 'text-green-600' : 'text-text-muted hover:text-text-main'"
              title="Copy command"
              @click="copyCommand(activeProfileCommand)"
            >
              <span class="material-symbols-outlined text-[14px]">{{ copiedCommand === activeProfileCommand ? "check" : "content_copy" }}</span>
            </button>
            <span class="hidden sm:inline">— every profile runs as its own agent with its own model.</span>
          </div>
        </div>

        <div class="flex flex-col gap-2">
          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Select Endpoint</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <BaseUrlSelect v-model="customBaseUrl" :requires-external-url="tool.requiresExternalUrl" :tunnel-enabled="tunnelEnabled" :tunnel-public-url="tunnelPublicUrl" :tailscale-enabled="tailscaleEnabled" :tailscale-url="tailscaleUrl" :current-url="currentBaseUrl" />
          </div>

          <div v-if="hermesStatus?.settings?.model?.base_url" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Current</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <span class="flex h-9 min-w-0 items-center truncate rounded-full px-3 text-xs text-text-muted lg-inset">{{ hermesStatus.settings.model.base_url }}</span>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="cloudEnabled" />
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Default Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="relative w-full min-w-0">
              <input type="text" v-model="selectedModel" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
              <button v-if="selectedModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="selectedModel = ''">
                <span class="material-symbols-outlined" style="font-size: 14px">close</span>
              </button>
            </div>
            <button type="button" :disabled="!hasCatalogModels" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openDefaultPicker">
              Select
            </button>
          </div>

          <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">Audio STT</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <label class="flex items-center gap-2 text-xs text-text-muted cursor-pointer" title="Route Hermes voice &amp; audio transcription through 9router's /v1/audio/transcriptions — usage is tracked on this instance">
              <input type="checkbox" v-model="audioEnabled" class="w-3.5 h-3.5 accent-primary cursor-pointer shrink-0" />
              <span>Transcribe voice &amp; audio via 9router (per-profile)</span>
            </label>
            <span />
          </div>

          <div v-if="audioEnabled" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
            <span class="text-xs font-medium text-text-muted sm:text-right">STT Model</span>
            <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
            <div class="relative w-full min-w-0">
              <input type="text" v-model="sttModel" placeholder="provider/whisper-model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" />
              <button v-if="sttModel" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="sttModel = ''">
                <span class="material-symbols-outlined" style="font-size: 14px">close</span>
              </button>
            </div>
            <button type="button" :disabled="!hasCatalogModels" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openSttPicker">
              Select
            </button>
          </div>

          <details class="group">
            <summary class="cursor-pointer select-none text-xs font-semibold text-text-main hover:text-primary transition-colors">
              <span class="material-symbols-outlined align-middle text-[16px] text-text-muted group-open:rotate-90 transition-transform">chevron_right</span>
              Model Roles (optional)
            </summary>
            <div class="mt-2 flex flex-col gap-1.5">
              <div v-for="role in HERMES_ROLES" :key="role.id" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
                <span class="truncate text-xs font-medium text-text-muted sm:text-right" :title="role.label">{{ role.label }}</span>
                <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
                <div class="relative w-full min-w-0">
                  <input
                    type="text"
                    :value="roleModels[role.id] || ''"
                    placeholder="inherit default"
                    class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                    @input="roleModels[role.id] = $event.target.value"
                  />
                  <button v-if="roleModels[role.id]" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="roleModels[role.id] = ''">
                    <span class="material-symbols-outlined" style="font-size: 14px">close</span>
                  </button>
                </div>
                <button
                  type="button"
                  :disabled="!hasCatalogModels"
                  :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`"
                  @click="openRolePicker(role)"
                >
                  Select
                </button>
              </div>
              <p class="text-xs text-text-muted">Empty roles inherit the default model.</p>
            </div>
          </details>
        </div>

        <div class="flex flex-col sm:flex-row sm:items-center gap-2">
          <!-- ponytail: Apply nyata POST /api/cli-tools/hermes-settings; error server ditampilkan via message. -->

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs ${message.type === 'success' ? 'bg-green-500/10 text-green-600' : 'bg-red-500/10 text-red-600'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === "success" ? "check_circle" : "error" }}</span>
        <span>{{ message.text }}</span>
      </div>
          <Button variant="primary" size="md" :disabled="!canApply" class="w-full sm:w-auto" @click="handleApply">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>Apply
          </Button>
          <!-- ponytail: Apply to All nyata POST /api/cli-tools/hermes-settings {applyToAll:true}; error server ditampilkan. -->
          <Button v-if="profiles.length > 1" variant="secondary" size="sm" :disabled="applying" title="Set the endpoint and API key on every profile that routes through 9router. Each profile keeps its own model." class="w-full sm:w-auto" @click="handleApplyAll">
            <span class="material-symbols-outlined text-[14px] mr-1">groups</span>Apply to All Profiles
          </Button>
          <!-- ponytail: Reset nyata DELETE /api/cli-tools/hermes-settings?profile=...; error server ditampilkan. -->
          <Button variant="secondary" size="md" :disabled="!hermesStatus?.has9Router && !hermesStatus?.has9RouterStt" class="w-full sm:w-auto" @click="handleReset">
            <span class="material-symbols-outlined text-[14px] mr-1">restore</span>Reset
          </Button>
          <Button variant="ghost" size="md" class="w-full sm:w-auto" @click="showManual = true">
            <span class="material-symbols-outlined text-[14px] mr-1">content_copy</span>Manual Config
          </Button>
        </div>
      </div>
    </div>
  </Card>

  <!-- Manual Config (padanan lokal ManualConfigModal asal) -->
  <ManualConfigModal :is-open="showManual" title="Hermes Agent - Manual Configuration" :configs="manualConfigs" @close="showManual = false" />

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
