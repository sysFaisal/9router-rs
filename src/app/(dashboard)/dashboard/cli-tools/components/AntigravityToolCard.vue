<!-- ponytail: port visual 1:1 dari 9router cli-tools/components/AntigravityToolCard.js. MITM asal memanggil API (start/stop/alias) — status statis Stopped; Start/Stop/Save Mappings + modal sudo dibuat disabled/no-op (jangan spawn proses, jangan sukses palsu). ModelSelectModal Vue belum terport -> dirender lokal setara. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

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
});

defineEmits(["toggle"]);

const status = ref({ running: false, certExists: false, dnsConfigured: false, isWin: false });
const modelMappings = ref({});
const modalOpen = ref(false);
const currentEditingAlias = ref("");
const selectedApiKey = ref(previewApiKeys[0].key);

const isRunning = computed(() => status.value.running);
const catalogModelCount = computed(() => previewModels.length);
const steps = computed(() => [
  { key: "cert", label: "Cert", ok: status.value.certExists },
  { key: "server", label: "Server", ok: status.value.running },
  { key: "dns", label: "DNS", ok: status.value.dnsConfigured },
]);

// ponytail: Start/Stop/Save asal memanggil API MITM — disabled/no-op di slice statis.
function noopServerAction() {}

function openModelPicker(alias) {
  currentEditingAlias.value = alias;
  modalOpen.value = true;
}
function pickPreviewModel(model) {
  if (currentEditingAlias.value) modelMappings.value = { ...modelMappings.value, [currentEditingAlias.value]: model.value };
  modalOpen.value = false;
}
function setMapping(alias, value) {
  modelMappings.value = { ...modelMappings.value, [alias]: value };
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
        <template v-for="(step, i) in steps" :key="step.key">
          <div class="flex items-center gap-1 px-2 py-1 rounded-md">
            <span :class="`material-symbols-outlined text-[14px] ${step.ok ? 'text-green-500' : 'text-text-muted'}`">{{ step.ok ? "check_circle" : "radio_button_unchecked" }}</span>
            <span :class="`text-xs font-medium ${step.ok ? 'text-green-500' : 'text-text-muted'}`">{{ step.label }}</span>
          </div>
          <span v-if="i < 2" class="material-symbols-outlined text-[12px] text-text-muted">arrow_forward</span>
        </template>
      </div>

      <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
        <!-- ponytail: Start MITM asal memanggil API + spawn proses — disabled di slice statis. -->
        <button type="button" disabled title="MITM belum tersedia di preview statis" class="px-4 py-2 rounded-lg bg-brand-500/10 border border-brand-500/30 text-primary font-medium text-sm flex items-center gap-2 hover:bg-brand-500/20 transition-colors disabled:opacity-50 disabled:cursor-not-allowed w-fit" @click="noopServerAction">
          <span class="material-symbols-outlined text-[18px]">play_circle</span>
          Start MITM
        </button>
      </div>

      <!-- ponytail: tahap running (API Key + mapping) dirender statis; asal hanya tampil saat MITM jalan — di sini selalu tampil setara agar visual lengkap. -->
      <div class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
        <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
        <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
        <select v-model="selectedApiKey" class="h-9 w-full min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25">
          <option v-for="key in (apiKeys.length ? apiKeys : previewApiKeys)" :key="key.id" :value="key.key">{{ key.key }}</option>
        </select>
      </div>

      <div v-for="model in (tool.defaultModels || [])" :key="model.alias" class="grid grid-cols-1 gap-1.5 sm:grid-cols-[8rem_auto_1fr_auto] sm:items-center sm:gap-2">
        <span class="text-xs font-medium text-text-muted sm:text-right">{{ model.name }}</span>
        <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
        <div class="relative w-full min-w-0">
          <input type="text" :value="modelMappings[model.alias] || ''" placeholder="provider/model-id" class="h-9 w-full min-w-0 rounded-full pl-3 pr-8 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25" @input="setMapping(model.alias, $event.target.value)" />
          <button v-if="modelMappings[model.alias]" type="button" class="absolute right-2 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500" title="Clear" @click="setMapping(model.alias, '')"><span class="material-symbols-outlined" style="font-size: 14px">close</span></button>
        </div>
        <button type="button" :disabled="!catalogModelCount" :class="`h-9 w-full whitespace-nowrap rounded-full px-3 text-xs transition-colors sm:w-auto sm:shrink-0 ${catalogModelCount ? 'lg-inset text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="openModelPicker(model.alias)">
          Select
        </button>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
        <Button variant="primary" size="sm" disabled title="Simpan mapping asal memanggil API — non-operasional di preview statis" @click="noopServerAction">
          <span class="material-symbols-outlined text-[14px] mr-1">save</span>
          Save Mappings
        </Button>
      </div>

      <div class="flex flex-col gap-1.5 px-1">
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

  <!-- Model picker (padanan lokal ModelSelectModal asal; daftar dari previewProviders/previewModels lokal) -->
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
