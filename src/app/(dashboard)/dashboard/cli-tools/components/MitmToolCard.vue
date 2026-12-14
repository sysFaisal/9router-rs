<!-- ponytail: port 1:1 dari 9router cli-tools/components/MitmToolCard.js. Mappings GET|PUT /api/cli-tools/antigravity-mitm/alias nyata; DNS PATCH /api/cli-tools/antigravity-mitm nyata (error server ditampilkan). TOOL_HOSTS disalin lokal dari shared/constants/mitmToolHosts.js asal. -->
<script setup>
import { computed, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const TOOL_HOSTS = {
  antigravity: ["daily-cloudcode-pa.googleapis.com", "cloudcode-pa.googleapis.com"],
  copilot: ["api.individual.githubcopilot.com"],
  kiro: ["runtime.us-east-1.kiro.dev", "q.us-east-1.amazonaws.com", "codewhisperer.us-east-1.amazonaws.com"],
  cursor: ["api2.cursor.sh"],
};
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

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: false },
  serverRunning: { type: Boolean, default: false },
  dnsActive: { type: Boolean, default: false },
  hasCachedPassword: { type: Boolean, default: false },
  needsSudoPassword: { type: Boolean, default: true },
  isWin: { type: Boolean, default: false },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  hasActiveProviders: { type: Boolean, default: false },
  modelAliases: { type: Object, default: () => ({}) },
  cloudEnabled: { type: Boolean, default: false },
});

const emit = defineEmits(["toggle", "dnsChange"]);

const modelMappings = ref({});
const modalOpen = ref(false);
const currentEditingAlias = ref("");
const loading = ref(false);
const warning = ref(null);
const showPasswordModal = ref(false);
const sudoPassword = ref("");
const pendingDnsAction = ref(null);
const modalError = ref(null);

const mitmHosts = computed(() => TOOL_HOSTS[props.tool.id] || []);
const catalogModelCount = computed(() => previewModels.length);
const canRunWithoutPassword = computed(() => props.isWin || props.hasCachedPassword || props.needsSudoPassword === false);

async function loadSavedMappings() {
  try {
    const res = await fetch(`/api/cli-tools/antigravity-mitm/alias?tool=${props.tool.id}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (Object.keys(data.aliases || {}).length > 0) modelMappings.value = data.aliases;
  } catch { /* ignore seperti asal */ }
}

async function saveMappings(mappings) {
  try {
    await fetch("/api/cli-tools/antigravity-mitm/alias", {
      method: "PUT", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tool: props.tool.id, mappings }),
    });
  } catch { /* ignore seperti asal */ }
}

watch(() => props.isExpanded, (open) => { if (open) loadSavedMappings(); });

function openModelPicker(alias) {
  currentEditingAlias.value = alias;
  modalOpen.value = true;
}
function pickPreviewModel(model) {
  if (!currentEditingAlias.value) return;
  const updated = { ...modelMappings.value, [currentEditingAlias.value]: model.value };
  modelMappings.value = updated;
  saveMappings(updated);
  modalOpen.value = false;
}
function setMapping(alias, value) {
  modelMappings.value = { ...modelMappings.value, [alias]: value };
}
function handleMappingBlur(alias, value) {
  saveMappings({ ...modelMappings.value, [alias]: value });
}
function clearMapping(alias) {
  setMapping(alias, "");
  saveMappings({ ...modelMappings.value, [alias]: "" });
}

async function doDnsAction(action, password) {
  loading.value = true;
  warning.value = null;
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm", {
      method: "PATCH", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tool: props.tool.id, action, sudoPassword: password }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || "Failed to toggle DNS");
    if (action === "enable") warning.value = `Restart ${props.tool.name} to apply changes`;
    showPasswordModal.value = false;
    sudoPassword.value = "";
    emit("dnsChange", data);
  } catch (e) {
    warning.value = e?.message || "Failed to toggle DNS";
  } finally {
    loading.value = false;
    pendingDnsAction.value = null;
  }
}

function handleDnsToggle() {
  if (!props.serverRunning) return;
  const action = props.dnsActive ? "disable" : "enable";
  if (canRunWithoutPassword.value) {
    doDnsAction(action, "");
  } else {
    pendingDnsAction.value = action;
    showPasswordModal.value = true;
    modalError.value = null;
  }
}

function handleConfirmPassword() {
  if (!sudoPassword.value.trim()) {
    modalError.value = "Sudo password is required";
    return;
  }
  doDnsAction(pendingDnsAction.value, sudoPassword.value);
}

function closePasswordModal() {
  showPasswordModal.value = false;
  sudoPassword.value = "";
  modalError.value = null;
}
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
          <div class="flex flex-wrap items-center gap-2">
            <h3 class="font-medium text-sm">{{ tool.name }}</h3>
            <Badge v-if="!serverRunning" variant="default" size="sm">Server off</Badge>
            <Badge v-else-if="dnsActive" variant="success" size="sm">Active</Badge>
            <Badge v-else variant="warning" size="sm">DNS off</Badge>
          </div>
          <p class="text-xs text-text-muted sm:truncate">Intercept {{ tool.name }} requests via MITM proxy</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-4 pt-4 border-t border-border flex flex-col gap-4">
      <div v-if="mitmHosts.length > 0" class="mt-2 rounded-md border border-border bg-surface/50 px-2 py-1.5">
        <p class="text-[10px] font-medium tracking-wide text-text-main/80 mb-1">
          Edit hosts file manually to add the following entries:
        </p>
        <ul class="list-none space-y-0.5 font-mono text-[10px] text-text-muted break-all">
          <li v-for="h in mitmHosts" :key="h">127.0.0.1 {{ h }}</li>
        </ul>
      </div>

      <div class="flex flex-col gap-0.5 text-[11px] text-text-muted px-1">
        <p>Toggle DNS to redirect {{ tool.name }} traffic through 9Router via MITM.</p>
        <p v-if="!dnsActive" class="text-amber-700 text-[10px] mt-1">
          ⚠️ Enable DNS to edit model mappings
        </p>
      </div>

      <div v-if="(tool.defaultModels || []).length > 0" class="flex flex-col gap-2">
        <div v-for="model in tool.defaultModels" :key="model.alias" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[9rem_auto_1fr_auto] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">{{ model.name }}</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <div class="relative w-full min-w-0">
            <input
              type="text"
              :value="modelMappings[model.alias] || ''"
              placeholder="provider/model-id"
              :disabled="!props.dnsActive"
              :class="`h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 ${!props.dnsActive ? 'opacity-50 cursor-not-allowed' : ''}`"
              @input="setMapping(model.alias, $event.target.value)"
              @blur="handleMappingBlur(model.alias, $event.target.value)"
            />
            <button v-if="modelMappings[model.alias]" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="clearMapping(model.alias)"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
          </div>
          <button
            type="button"
            :disabled="!props.hasActiveProviders || !props.dnsActive"
            :class="`h-9 rounded-full px-3 text-xs transition-colors ${props.hasActiveProviders && props.dnsActive ? 'lg-inset hover:border-primary cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`"
            @click="openModelPicker(model.alias)"
          >
            Select
          </button>
        </div>
      </div>

      <p v-else-if="tool.defaultModels && tool.defaultModels.length === 0" class="text-xs text-text-muted px-1">Model mappings will be available soon.</p>

      <div class="flex flex-col gap-2 sm:items-start">
        <button
          v-if="props.dnsActive"
          type="button"
          :disabled="!props.serverRunning || loading"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-2 text-xs font-medium text-red-500 transition-colors hover:bg-red-500/20 disabled:cursor-not-allowed disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="handleDnsToggle"
        >
          <span class="material-symbols-outlined text-[16px]">stop_circle</span>
          Stop DNS
        </button>
        <button
          v-else
          type="button"
          :disabled="!props.serverRunning || loading"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/30 bg-primary/10 px-4 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/20 disabled:cursor-not-allowed disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="handleDnsToggle"
        >
          <span class="material-symbols-outlined text-[16px]">play_circle</span>
          Start DNS
        </button>
        <div v-if="warning" class="flex items-center gap-2 px-2 py-1.5 rounded text-xs text-amber-500">
          <span class="material-symbols-outlined text-[14px]">warning</span>
          <span>{{ warning }}</span>
        </div>
      </div>
    </div>
  </Card>

  <Modal :is-open="showPasswordModal" title="Sudo Password Required" size="sm" @close="closePasswordModal">
    <template #footer>
      <Button variant="ghost" size="sm" :disabled="loading" @click="closePasswordModal">Cancel</Button>
      <Button variant="primary" size="sm" :disabled="loading" @click="handleConfirmPassword">Confirm</Button>
    </template>
    <div class="flex flex-col gap-4">
      <div class="flex items-start gap-3 p-3 bg-amber-500/10 border border-amber-500/30 rounded-[12px]">
        <span aria-hidden="true" class="material-symbols-outlined text-amber-700 dark:text-amber-400 text-[20px]">warning</span>
        <p class="text-xs text-text-muted">Required to modify DNS entries</p>
      </div>
      <Input v-model="sudoPassword" label="Sudo password" type="password" autocomplete="current-password" placeholder="Enter sudo password" @keydown.enter="handleConfirmPassword" />
      <div v-if="modalError" role="alert" class="flex items-center gap-2 px-2 py-1.5 rounded text-xs bg-red-500/10 text-red-700 dark:text-red-400">
        <span aria-hidden="true" class="material-symbols-outlined text-[14px]">error</span>
        <span>{{ modalError }}</span>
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
