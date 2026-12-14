<!-- ponytail: port 1:1 dari 9router cli-tools/components/AntigravityToolCard.js. Status/mappings/start/stop nyata ke /api/cli-tools/antigravity-mitm(+alias) seperti asal; start bisa gagal eksplisit dari manager (transport TLS belum ada) dan error ditampilkan apa adanya. sudoPassword hanya ke route MITM lokal, tidak di-log. Model picker tetap katalog preview lokal (tanpa data koneksi baru). -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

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
const previewStatus = { running: false, certExists: false, dnsConfigured: false, isWin: false, hasCachedPassword: false, needsSudoPassword: true };
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModelMappings = {
  "gemini-4-carbon-high": "gm/gemini-2.5-pro",
  "gemini-4-carbon-medium": "gm/gemini-2.5-flash",
  "gemini-4-carbon-low": "gm/gemini-2.5-flash",
  "gemini-4-argon-high": "cx/gpt-5",
  "gemini-4-argon-medium": "cx/gpt-5-mini",
  "gemini-4-argon-low": "cx/gpt-5-mini",
  "gemini-4-neon-xhigh": "cc/claude-opus-4-5",
  "gemini-4-neon-high": "cc/claude-sonnet-4-5",
  "gemini-4-neon-medium": "cc/claude-sonnet-4-5",
  "gemini-4-neon-low": "cc/claude-haiku-4-5",
  "gemini-4-hydrogen-xhigh": "gm/gemini-2.5-pro",
  "gemini-4-hydrogen-high": "gm/gemini-2.5-pro",
  "gemini-4-hydrogen-medium": "gm/gemini-2.5-flash",
  "gemini-4-hydrogen-low": "gm/gemini-2.5-flash",
  "gemini-3.8-flash-high": "gm/gemini-2.5-pro",
  "gemini-3.8-flash-medium": "gm/gemini-2.5-flash",
  "gemini-3.8-flash-low": "gm/gemini-2.5-flash",
  "gemini-3.7-flash-high": "gm/gemini-2.5-pro",
  "gemini-3.7-flash-medium": "gm/gemini-2.5-flash",
  "gemini-3.7-flash-low": "gm/gemini-2.5-flash",
  "gemini-3.6-flash-high": "gm/gemini-2.5-pro",
  "gemini-3.6-flash-medium": "gm/gemini-2.5-flash",
  "gemini-3.6-flash-low": "gm/gemini-2.5-flash",
  "gemini-3.1-pro-high": "gm/gemini-2.5-pro",
  "gemini-3.1-pro-low": "gm/gemini-2.5-flash",
  "gemini-pro-agent": "gm/gemini-2.5-pro",
  "claude-sonnet-5-5": "cc/claude-sonnet-4-5",
  "claude-sonnet-5-5-low": "cc/claude-sonnet-4-5",
  "claude-sonnet-5-5-medium": "cc/claude-sonnet-4-5",
  "claude-sonnet-5-5-high": "cc/claude-sonnet-4-5",
  "claude-sonnet-5-5-max": "cc/claude-opus-4-5",
  "claude-opus-5-5": "cc/claude-opus-4-5",
  "claude-opus-5-5-low": "cc/claude-opus-4-5",
  "claude-opus-5-5-medium": "cc/claude-opus-4-5",
  "claude-opus-5-5-high": "cc/claude-opus-4-5",
  "claude-opus-5-5-max": "cc/claude-opus-4-5",
  "claude-sonnet-4-6": "cc/claude-sonnet-4-5",
  "claude-opus-4-6-thinking": "cc/claude-opus-4-5",
  "gpt-oss-120b-medium": "oc/mimo-v2.6-flash-free",
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewDefaultModels = [
  { id: "gemini-4-carbon-high", name: "Gemini 4 Carbon (High)", alias: "gemini-4-carbon-high" },
  { id: "gemini-4-carbon-medium", name: "Gemini 4 Carbon (Medium)", alias: "gemini-4-carbon-medium" },
  { id: "gemini-4-carbon-low", name: "Gemini 4 Carbon (Low)", alias: "gemini-4-carbon-low" },
  { id: "gemini-4-argon-high", name: "Gemini 4 Argon (High)", alias: "gemini-4-argon-high" },
  { id: "gemini-4-argon-medium", name: "Gemini 4 Argon (Medium)", alias: "gemini-4-argon-medium" },
  { id: "gemini-4-argon-low", name: "Gemini 4 Argon (Low)", alias: "gemini-4-argon-low" },
  { id: "gemini-4-neon-xhigh", name: "Gemini 4 Neon (XHigh)", alias: "gemini-4-neon-xhigh" },
  { id: "gemini-4-neon-high", name: "Gemini 4 Neon (High)", alias: "gemini-4-neon-high" },
  { id: "gemini-4-neon-medium", name: "Gemini 4 Neon (Medium)", alias: "gemini-4-neon-medium" },
  { id: "gemini-4-neon-low", name: "Gemini 4 Neon (Low)", alias: "gemini-4-neon-low" },
  { id: "gemini-4-hydrogen-xhigh", name: "Gemini 4 Hydrogen (XHigh)", alias: "gemini-4-hydrogen-xhigh" },
  { id: "gemini-4-hydrogen-high", name: "Gemini 4 Hydrogen (High)", alias: "gemini-4-hydrogen-high" },
  { id: "gemini-4-hydrogen-medium", name: "Gemini 4 Hydrogen (Medium)", alias: "gemini-4-hydrogen-medium" },
  { id: "gemini-4-hydrogen-low", name: "Gemini 4 Hydrogen (Low)", alias: "gemini-4-hydrogen-low" },
  { id: "gemini-3.8-flash-high", name: "Gemini 3.8 Flash (High)", alias: "gemini-3.8-flash-high" },
  { id: "gemini-3.8-flash-medium", name: "Gemini 3.8 Flash (Medium) / Default", alias: "gemini-3.8-flash-medium", mandatory: true },
  { id: "gemini-3.8-flash-low", name: "Gemini 3.8 Flash (Low)", alias: "gemini-3.8-flash-low" },
  { id: "gemini-3.7-flash-high", name: "Gemini 3.7 Flash (High)", alias: "gemini-3.7-flash-high" },
  { id: "gemini-3.7-flash-medium", name: "Gemini 3.7 Flash (Medium)", alias: "gemini-3.7-flash-medium" },
  { id: "gemini-3.7-flash-low", name: "Gemini 3.7 Flash (Low)", alias: "gemini-3.7-flash-low" },
  { id: "gemini-3.6-flash-high", name: "Gemini 3.6 Flash (High)", alias: "gemini-3.6-flash-high" },
  { id: "gemini-3.6-flash-medium", name: "Gemini 3.6 Flash (Medium)", alias: "gemini-3.6-flash-medium" },
  { id: "gemini-3.6-flash-low", name: "Gemini 3.6 Flash (Low)", alias: "gemini-3.6-flash-low" },
  { id: "gemini-3.1-pro-high", name: "Gemini 3.1 Pro (High)", alias: "gemini-3.1-pro-high" },
  { id: "gemini-3.1-pro-low", name: "Gemini 3.1 Pro (Low)", alias: "gemini-3.1-pro-low" },
  { id: "gemini-pro-agent", name: "Gemini 3.1 Pro (High) / Legacy", alias: "gemini-pro-agent" },
  { id: "claude-sonnet-5-5", name: "Claude Sonnet 5.5 (Thinking)", alias: "claude-sonnet-5-5" },
  { id: "claude-sonnet-5-5-low", name: "Claude Sonnet 5.5 (Low)", alias: "claude-sonnet-5-5-low" },
  { id: "claude-sonnet-5-5-medium", name: "Claude Sonnet 5.5 (Medium)", alias: "claude-sonnet-5-5-medium" },
  { id: "claude-sonnet-5-5-high", name: "Claude Sonnet 5.5 (High)", alias: "claude-sonnet-5-5-high" },
  { id: "claude-sonnet-5-5-max", name: "Claude Sonnet 5.5 (Max)", alias: "claude-sonnet-5-5-max" },
  { id: "claude-opus-5-5", name: "Claude Opus 5.5 (Thinking)", alias: "claude-opus-5-5" },
  { id: "claude-opus-5-5-low", name: "Claude Opus 5.5 (Low)", alias: "claude-opus-5-5-low" },
  { id: "claude-opus-5-5-medium", name: "Claude Opus 5.5 (Medium)", alias: "claude-opus-5-5-medium" },
  { id: "claude-opus-5-5-high", name: "Claude Opus 5.5 (High)", alias: "claude-opus-5-5-high" },
  { id: "claude-opus-5-5-max", name: "Claude Opus 5.5 (Max)", alias: "claude-opus-5-5-max" },
  { id: "claude-sonnet-4-6", name: "Claude Sonnet 4.6 (Thinking)", alias: "claude-sonnet-4-6" },
  { id: "claude-opus-4-6-thinking", name: "Claude Opus 4.6 (Thinking)", alias: "claude-opus-4-6-thinking" },
  { id: "gpt-oss-120b-medium", name: "GPT-OSS 120B (Medium)", alias: "gpt-oss-120b-medium" },
];

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  onToggle: { type: Function, default: null },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  hasActiveProviders: { type: Boolean, default: false },
  cloudEnabled: { type: Boolean, default: false },
  initialStatus: { type: Object, default: null },
});

const emit = defineEmits(["toggle"]);

const status = ref(props.initialStatus || previewStatus);
const showPasswordModal = ref(false);
const sudoPassword = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || previewApiKeys[0].key);
const modelMappings = ref({ ...previewModelMappings });
const modalOpen = ref(false);
const currentEditingAlias = ref(null);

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
    if (value) status.value = value;
  },
);

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const hasCatalogModels = computed(() => previewModels.length > 0);
const isRunning = computed(() => status.value?.running === true);
const serverIsWindows = computed(() => status.value?.isWin === true);
const steps = computed(() => [
  { key: "cert", label: "Cert", ok: status.value?.certExists },
  { key: "server", label: "Server", ok: status.value?.running },
  { key: "dns", label: "DNS", ok: status.value?.dnsConfigured },
]);
const displayedModels = computed(() => (props.tool.defaultModels?.length ? props.tool.defaultModels : previewDefaultModels));
const canSaveMappings = computed(() => Object.keys(modelMappings.value).length > 0);

const loading = ref(false);
const message = ref(null);
const startingStep = ref(null);

const canRunWithoutPassword = computed(() => serverIsWindows.value || status.value?.hasCachedPassword || status.value?.needsSudoPassword === false);

async function fetchStatus() {
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm", { credentials: "same-origin" });
    if (res.ok) status.value = await res.json();
  } catch { status.value = { running: false }; }
}
async function loadSavedMappings() {
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm/alias?tool=antigravity", { credentials: "same-origin" });
    if (res.ok) {
      const data = await res.json();
      const aliases = data.aliases || {};
      if (Object.keys(aliases).length > 0) modelMappings.value = aliases;
    }
  } catch { /* preview mappings tetap dipakai */ }
}
onMounted(() => { fetchStatus(); loadSavedMappings(); });
watch(() => props.isExpanded, (v) => { if (v) { fetchStatus(); loadSavedMappings(); } });

async function doStart(password) {
  loading.value = true; message.value = null; startingStep.value = "cert";
  try {
    const keyToUse = selectedApiKey.value?.trim() || props.apiKeys?.[0]?.key || (!props.cloudEnabled ? "sk_9router" : null);
    const res = await fetch("/api/cli-tools/antigravity-mitm", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ apiKey: keyToUse, sudoPassword: password }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      message.value = { type: "success", text: "MITM started" };
      showPasswordModal.value = false; sudoPassword.value = "";
      fetchStatus();
    } else {
      message.value = { type: "error", text: data.error || "Failed to start" };
    }
  } catch (e) {
    message.value = { type: "error", text: e?.message || "Failed to start" };
  } finally { loading.value = false; startingStep.value = null; }
}
async function doStop(password) {
  loading.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm", {
      method: "DELETE", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ sudoPassword: password }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      message.value = { type: "success", text: "MITM stopped" };
      showPasswordModal.value = false; sudoPassword.value = "";
      fetchStatus();
    } else {
      message.value = { type: "error", text: data.error || "Failed to stop" };
    }
  } catch (e) {
    message.value = { type: "error", text: e?.message || "Failed to stop" };
  } finally { loading.value = false; }
}
function handleStart() { message.value = null; if (canRunWithoutPassword.value) doStart(""); else showPasswordModal.value = true; }
function handleStop() { message.value = null; if (canRunWithoutPassword.value) doStop(""); else showPasswordModal.value = true; }
function handleConfirmPassword() {
  if (!sudoPassword.value.trim()) { message.value = { type: "error", text: "Sudo password is required" }; return; }
  if (status.value?.running) doStop(sudoPassword.value); else doStart(sudoPassword.value);
}
async function handleSaveMappings() {
  loading.value = true; message.value = null;
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm/alias", {
      method: "PUT", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tool: "antigravity", mappings: modelMappings.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || "Failed to save mappings");
    message.value = { type: "success", text: "Mappings saved!" };
  } catch (e) {
    message.value = { type: "error", text: e?.message || "Failed to save mappings" };
  } finally { loading.value = false; }
}

function handleToggle() {
  if (typeof props.onToggle === "function") props.onToggle();
  else emit("toggle");
}
function openModelSelector(alias) {
  currentEditingAlias.value = alias;
  modalOpen.value = true;
}
function handleModelSelect(model) {
  if (currentEditingAlias.value) {
    modelMappings.value = { ...modelMappings.value, [currentEditingAlias.value]: model.value };
  }
  modalOpen.value = false;
}
function handleModelMappingChange(alias, value) {
  modelMappings.value = { ...modelMappings.value, [alias]: value };
}
function closePasswordModal() {
  showPasswordModal.value = false;
  sudoPassword.value = "";
}
</script>

<template>
  <Card padding="xs" class="overflow-hidden">
    <div class="flex items-start justify-between gap-3 hover:cursor-pointer sm:items-center" @click="handleToggle">
      <div class="flex min-w-0 items-center gap-3">
        <div class="size-8 flex items-center justify-center shrink-0">
          <img src="/providers/antigravity.png" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" sizes="32px" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
        </div>
        <div class="min-w-0">
          <div class="flex min-w-0 flex-wrap items-center gap-2">
            <h3 class="font-medium text-sm">{{ tool.name }}</h3>
            <Badge v-if="isRunning" variant="success" size="sm">Active</Badge>
            <Badge v-else variant="default" size="sm">Inactive</Badge>
          </div>
          <p class="text-xs text-text-muted truncate">{{ tool.description }}</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-4 pt-4 border-t border-border flex flex-col gap-4">
      <div class="flex items-center gap-1">
        <div v-for="(step, i) in steps" :key="step.key" class="flex items-center">
          <div class="flex items-center gap-1 px-2 py-1 rounded-md">
            <span :class="`material-symbols-outlined text-[14px] ${step.ok ? 'text-green-500' : 'text-text-muted'}`">{{ step.ok ? "check_circle" : "radio_button_unchecked" }}</span>
            <span :class="`text-xs font-medium ${step.ok ? 'text-green-500' : 'text-text-muted'}`">{{ step.label }}</span>
          </div>
          <span v-if="i < 2" class="material-symbols-outlined text-[12px] text-text-muted">arrow_forward</span>
        </div>
      </div>

      <div v-if="message" role="alert" :class="`flex items-center gap-2 px-2 py-1.5 rounded text-xs border ${message.type === 'success' ? 'bg-green-500/10 text-green-600 border-green-500/20' : 'bg-red-500/10 text-red-600 dark:text-red-400 border-red-500/20'}`">
        <span class="material-symbols-outlined text-[14px]">{{ message.type === 'success' ? 'check_circle' : 'error' }}</span>
        <span>{{ message.text }}</span>
      </div>
      <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
        <button v-if="isRunning" type="button" :disabled="loading" class="px-4 py-2 rounded-lg bg-red-500/10 border border-red-500/30 text-red-500 font-medium text-sm flex items-center gap-2 hover:bg-red-500/20 transition-colors disabled:opacity-50" @click="handleStop">
          <span class="material-symbols-outlined text-[18px]">stop_circle</span>
          Stop MITM
        </button>
        <button v-else type="button" :disabled="loading" class="px-4 py-2 rounded-lg bg-brand-500/10 border border-brand-500/30 text-primary font-medium text-sm flex items-center gap-2 hover:bg-brand-500/20 transition-colors disabled:opacity-50 disabled:cursor-not-allowed" @click="handleStart">
          <span class="material-symbols-outlined text-[18px]">play_circle</span>
          Start MITM
        </button>
      </div>

      <!-- ponytail: tahap running (API Key + mapping) dirender statis setara asal; asal hanya tampil saat MITM jalan — preview menampilkan keduanya agar lengkap. -->
      <div class="contents">
        <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <select v-if="effectiveApiKeys.length > 0" v-model="selectedApiKey" class="h-9 w-full min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25">
            <option v-for="key in effectiveApiKeys" :key="key.id" :value="key.key">{{ key.key }}</option>
          </select>
          <span v-else class="min-w-0 rounded bg-surface/40 px-2 py-2 text-xs text-text-muted sm:py-1.5">
            {{ cloudEnabled ? "No API keys - Create one in Keys page" : "sk_9router (default)" }}
          </span>
        </div>

        <div v-for="model in displayedModels" :key="model.alias" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">{{ model.name }}</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <div class="relative w-full min-w-0">
            <input type="text" :value="modelMappings[model.alias] || ''" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" @input="handleModelMappingChange(model.alias, $event.target.value)" />
            <button v-if="modelMappings[model.alias]" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="handleModelMappingChange(model.alias, '')">
              <span class="material-symbols-outlined" style="font-size: 14px">close</span>
            </button>
          </div>
          <button
            type="button"
            :disabled="!hasCatalogModels"
            :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${hasCatalogModels ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`"
            @click="openModelSelector(model.alias)"
          >
            Select
          </button>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
          <Button variant="primary" size="sm" :disabled="!canSaveMappings || loading" @click="handleSaveMappings">
            <span class="material-symbols-outlined text-[14px] mr-1">save</span>
            Save Mappings
          </Button>
        </div>
      </div>

      <div v-if="!isRunning && serverIsWindows" class="flex items-center gap-2 px-2 py-1.5 rounded text-xs bg-yellow-500/10 text-yellow-600 border border-yellow-500/20">
        <span class="material-symbols-outlined text-[14px]">warning</span>
        <span>Windows: Run terminal (9Router) as Administrator to enable MITM</span>
      </div>

      <div v-if="!isRunning" class="flex flex-col gap-1.5 px-1">
        <p class="text-xs text-text-muted">
          <span class="font-medium text-text-main">How it works:</span> Intercepts Antigravity traffic via DNS redirect, letting you reroute models through 9Router.
        </p>
        <div class="flex flex-col gap-0.5 text-[11px] text-text-muted">
          <span>1. Generates SSL cert &amp; adds to system keychain</span>
          <span>2. Redirects <code class="text-[10px] bg-surface px-1 rounded">daily-cloudcode-pa.googleapis.com</code> → localhost</span>
          <span>3. Maps Antigravity models to any provider via 9Router</span>
        </div>
      </div>
    </div>
  </Card>

  <!-- Password Modal (setara Modal sudo asal; Confirm asal memanggil API MITM) -->
  <Modal :is-open="showPasswordModal" title="Sudo Password Required" size="sm" @close="closePasswordModal">
    <div class="flex flex-col gap-4">
      <div class="flex items-start gap-3 p-3 bg-yellow-500/10 border border-yellow-500/30 rounded-lg">
        <span class="material-symbols-outlined text-yellow-500 text-[20px]">warning</span>
        <p class="text-xs text-text-muted">Required for SSL certificate and DNS configuration</p>
      </div>

      <Input v-model="sudoPassword" type="password" placeholder="Enter sudo password" />

      <div class="flex items-center justify-end gap-2">
        <Button variant="ghost" size="sm" @click="closePasswordModal">
          Cancel
        </Button>
        <Button variant="primary" size="sm" :disabled="loading" @click="handleConfirmPassword">
          Confirm
        </Button>
      </div>
    </div>
  </Modal>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="modalOpen" :title="`Select model for ${currentEditingAlias}`" size="lg" @close="modalOpen = false">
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
