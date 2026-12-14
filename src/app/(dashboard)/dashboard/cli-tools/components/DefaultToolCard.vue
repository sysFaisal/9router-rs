<!-- ponytail: port visual 1:1 dari 9router cli-tools/components/DefaultToolCard.js. Copy lokal + replaceVars {{baseUrl}}/{{apiKey}}/{{model}} dipertahankan; -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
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
  toolId: { type: String, default: "" },
  tool: { type: Object, default: () => ({}) },
  isExpanded: { type: Boolean, default: true },
  baseUrl: { type: String, default: "http://localhost:20128" },
  apiKeys: { type: Array, default: () => [] },
  activeProviders: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
  tunnelEnabled: { type: Boolean, default: false },
});

defineEmits(["toggle"]);

const copiedField = ref(null);
const showModelModal = ref(false);
const modelValue = ref("");
const selectedApiKey = ref(previewApiKeys[0].key);

const { copy } = useCopyToClipboard();

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));
const hasActiveProviders = computed(() => previewModels.length > 0);
const catalogModelCount = computed(() => previewModels.length);

function replaceVars(text) {
  const keyToUse = selectedApiKey.value?.trim() ? selectedApiKey.value : !props.cloudEnabled ? "sk_9router" : "your-api-key";
  const normalizedBaseUrl = props.baseUrl || "http://localhost:20128";
  const baseUrlWithV1 = normalizedBaseUrl.endsWith("/v1") ? normalizedBaseUrl : `${normalizedBaseUrl}/v1`;
  return (text || "")
    .replace(/\{\{baseUrl\}\}/g, baseUrlWithV1)
    .replace(/\{\{apiKey\}\}/g, keyToUse)
    .replace(/\{\{model\}\}/g, modelValue.value || "provider/model-id");
}

function handleCopy(text, field) {
  copy(replaceVars(text), `toolcard-${field}`);
  copiedField.value = field;
  setTimeout(() => { copiedField.value = null; }, 2000);
}

function pickPreviewModel(model) {
  modelValue.value = model.value;
  showModelModal.value = false;
}

function noteClass(note) {
  const isWarning = note.type === "warning";
  const isError = note.type === "cloudCheck" && !props.cloudEnabled && !props.tunnelEnabled;
  if (isWarning) return { box: "bg-yellow-500/10 border-yellow-500/30", text: "text-yellow-600 dark:text-yellow-400", iconCls: "text-yellow-500", icon: "warning" };
  if (isError) return { box: "bg-red-500/10 border-red-500/30", text: "text-red-600 dark:text-red-400", iconCls: "text-red-500", icon: "error" };
  return { box: "bg-blue-500/10 border-blue-500/30", text: "text-blue-600 dark:text-blue-400", iconCls: "text-blue-500", icon: "info" };
}

function visibleNotes() {
  return (props.tool.notes || []).filter((note) => !(note.type === "cloudCheck" && (props.cloudEnabled || props.tunnelEnabled)));
}

function canShowGuide() {
  if (props.tool.requiresExternalUrl && !props.cloudEnabled && !props.tunnelEnabled) return false;
  if (props.tool.requiresCloud && !props.cloudEnabled) return false;
  return true;
}
</script>

<template>
  <Card padding="xs" class="overflow-hidden overflow-x-hidden">
    <div class="flex items-center justify-between hover:cursor-pointer" @click="$emit('toggle')">
      <div class="flex items-center gap-3">
        <div class="size-8 rounded-lg flex items-center justify-center shrink-0">
          <img v-if="tool.image" :src="tool.image" :alt="tool.name" width="32" height="32" class="size-8 object-contain rounded-lg" loading="lazy" decoding="async" @error="(e) => { e.target.style.display = 'none'; }" />
          <span v-else-if="tool.icon" class="material-symbols-outlined text-xl" :style="{ color: tool.color }">{{ tool.icon }}</span>
          <ProviderIcon v-else :provider-id="toolId" :size="18" :fallback-text="(toolId || '?').slice(0, 2).toUpperCase()" />
        </div>
        <div class="min-w-0">
          <h3 class="font-medium text-sm">{{ tool.name }}</h3>
          <p class="text-xs text-text-muted truncate">{{ tool.description }}</p>
        </div>
      </div>
      <span :class="`material-symbols-outlined text-text-muted text-[20px] transition-transform ${props.isExpanded ? 'rotate-180' : ''}`">expand_more</span>
    </div>

    <div v-if="props.isExpanded" class="mt-6 pt-6 border-t border-border">
      <div class="flex flex-col gap-4">
        <div v-if="visibleNotes().length" class="flex flex-col gap-2 mb-4">
          <div v-for="(note, index) in visibleNotes()" :key="index" :class="`flex items-start gap-3 p-3 rounded-lg border ${noteClass(note).box}`">
            <span :class="`material-symbols-outlined text-lg ${noteClass(note).iconCls}`">{{ noteClass(note).icon }}</span>
            <p :class="`text-sm ${noteClass(note).text}`">{{ note.text }}</p>
          </div>
        </div>

        <template v-if="canShowGuide()">
          <div v-for="item in tool.guideSteps" :key="item.step" class="flex items-start gap-4">
            <div class="size-8 rounded-full flex items-center justify-center shrink-0 text-sm font-semibold text-white" :style="{ backgroundColor: tool.color }">{{ item.step }}</div>
            <div class="flex-1 min-w-0">
              <p class="font-medium text-text-main">{{ item.title }}</p>
              <p v-if="item.desc" class="text-sm text-text-muted mt-0.5">{{ item.desc }}</p>
              <div v-if="item.type === 'apiKeySelector'" class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                <ApiKeySelect v-model="selectedApiKey" :api-keys="effectiveApiKeys" :cloud-enabled="cloudEnabled" class-name="flex-1" />
              </div>
              <div v-if="item.type === 'modelSelector'" class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                <input type="text" v-model="modelValue" placeholder="provider/model-id" class="w-full sm:w-auto flex-1 px-3 py-2 bg-bg-secondary rounded-lg text-sm border border-border focus:outline-none focus:ring-1 focus:ring-primary/50" />
                <button type="button" :disabled="!catalogModelCount" :class="`shrink-0 px-3 py-2 rounded-lg border text-sm transition-colors ${catalogModelCount ? 'bg-bg-secondary border-border text-text-main hover:border-brand-500 cursor-pointer' : 'opacity-50 cursor-not-allowed border-border'}`" @click="showModelModal = true">
                  Select Model
                </button>
                <template v-if="modelValue">
                  <button type="button" class="shrink-0 px-3 py-2 bg-bg-secondary hover:bg-bg-tertiary rounded-lg border border-border transition-colors" @click="handleCopy(modelValue, 'model')">
                    <span class="material-symbols-outlined text-lg">{{ copiedField === "model" ? "check" : "content_copy" }}</span>
                  </button>
                  <button type="button" class="p-2 text-text-muted hover:text-red-500 rounded transition-colors" title="Clear" @click="modelValue = ''">
                    <span class="material-symbols-outlined text-lg">close</span>
                  </button>
                </template>
              </div>
              <div v-if="item.value" class="mt-2 flex flex-col sm:flex-row sm:items-center gap-2">
                <code class="w-full sm:w-auto flex-1 px-3 py-2 bg-bg-secondary rounded-lg text-sm font-mono border border-border truncate">{{ replaceVars(item.value) }}</code>
                <button v-if="item.copyable" type="button" class="shrink-0 px-3 py-2 bg-bg-secondary hover:bg-bg-tertiary rounded-lg border border-border transition-colors" @click="handleCopy(item.value, `${item.step}-${item.title}`)">
                  <span class="material-symbols-outlined text-lg">{{ copiedField === `${item.step}-${item.title}` ? "check" : "content_copy" }}</span>
                </button>
              </div>
            </div>
          </div>

          <div v-if="tool.codeBlock" class="mt-2">
            <div class="flex items-center justify-between mb-2">
              <span class="text-xs text-text-muted uppercase tracking-wide">{{ tool.codeBlock.language }}</span>
              <button type="button" class="flex items-center gap-1 px-2 py-1 text-xs bg-bg-secondary hover:bg-bg-tertiary rounded border border-border transition-colors" @click="handleCopy(tool.codeBlock.code, 'codeblock')">
                <span class="material-symbols-outlined text-sm">{{ copiedField === "codeblock" ? "check" : "content_copy" }}</span>
                {{ copiedField === "codeblock" ? "Copied!" : "Copy" }}
              </button>
            </div>
            <pre class="p-4 bg-bg-secondary rounded-lg border border-border overflow-x-auto"><code class="text-sm font-mono whitespace-pre">{{ replaceVars(tool.codeBlock.code) }}</code></pre>
          </div>
        </template>
        <p v-else class="text-text-muted text-sm">Coming soon...</p>
      </div>
    </div>
  </Card>

  <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal dalam file ini dipertahankan karena hanya model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
  <Modal :is-open="showModelModal" title="Select Model" size="lg" @close="showModelModal = false">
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
