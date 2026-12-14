<!-- ponytail: port 1:1 dari 9router providers/components/ModelsCard.js (+ ModelRow/AddCustomModelModal inline asal di file ini). Fetch alias/custom/test asal diganti preview lokal; add/delete/test/set-alias asal memanggil API -> disabled/no-op lokal (tidak ada fetch, tidak ada sukses palsu); copy lokal dipertahankan. ModelRow inline asal dirender lokal setara di file ini; ModelRow.vue [id] adalah port ModelRow.js store yang berbeda (onDisable/caps/thinkingSuffix). -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Modal from "@/shared/components/Modal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModelsByProvider = {
  claude: [
    { id: "claude-sonnet-4-5", name: "Claude Sonnet 4.5" },
    { id: "claude-opus-4-5", name: "Claude Opus 4.5" },
    { id: "claude-haiku-4-5", name: "Claude Haiku 4.5" },
  ],
  codex: [
    { id: "gpt-5", name: "GPT-5" },
    { id: "gpt-5-mini", name: "GPT-5 Mini" },
  ],
  gemini: [
    { id: "gemini-2.5-pro", name: "Gemini 2.5 Pro" },
    { id: "gemini-2.5-flash", name: "Gemini 2.5 Flash" },
  ],
  anthropic: [
    { id: "claude-sonnet-4-20250514", name: "Claude Sonnet 4" },
    { id: "claude-3-5-sonnet-20241022", name: "Claude 3.5 Sonnet" },
  ],
  openai: [
    { id: "gpt-4o", name: "GPT-4o" },
    { id: "gpt-4o-mini", name: "GPT-4o Mini" },
  ],
  tts: [
    { id: "tts-1", name: "TTS-1", kind: "tts" },
    { id: "tts-1-hd", name: "TTS-1 HD", kind: "tts" },
  ],
  embedding: [
    { id: "text-embedding-3-small", name: "Text Embedding 3 Small", kind: "embedding" },
  ],
};
const previewAliasByProvider = {
  claude: "cc",
  codex: "cx",
  gemini: "gm",
  anthropic: "anthropic",
  openai: "openai",
};

const props = defineProps({
  providerId: { type: String, required: true },
  kindFilter: { type: String, default: undefined },
  providerAliasOverride: { type: String, default: undefined },
});

const { copied, copy } = useCopyToClipboard();

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCustomModels = ref([
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "cc", type: "llm" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "cx", type: "llm" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "gm", type: "llm" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "anthropic", type: "llm" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "openai", type: "llm" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "tts", type: "tts" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "embedding", type: "embedding" },
  { id: "my-custom-model", name: "My Custom Model", providerAlias: "stt", type: "stt" },
]);

const modelTestResults = ref({});
const testingModelId = ref(null);
const testError = ref("");
const showAddCustomModel = ref(false);
const customModelId = ref("");

const providerAlias = computed(
  () => props.providerAliasOverride || previewAliasByProvider[props.providerId] || props.providerId,
);
const effectiveType = computed(() => props.kindFilter || "llm");

const getModelKind = (m, fallback = null) => m?.kind || m?.type || fallback;

// Built-in models — filter by kindFilter if provided (ported from asal)
const builtInModels = computed(() => {
  const allBuiltIn = previewModelsByProvider[props.providerId] || [];
  if (!props.kindFilter) return allBuiltIn;
  return allBuiltIn.filter((m) => {
    if (m.kinds) return m.kinds.includes(props.kindFilter);
    return getModelKind(m, "llm") === props.kindFilter;
  });
});

// Custom models for this provider + kind, dedupe vs built-in (ported from asal)
const myCustomModels = computed(() =>
  (liveCustomModels.value ?? previewCustomModels.value).filter(
    (m) =>
      m.providerAlias === providerAlias.value &&
      getModelKind(m, "llm") === effectiveType.value &&
      !builtInModels.value.some((b) => b.id === m.id),
  ),
);

// ponytail: applyQoderModelNames asal (qd/qdcn) dari shared util dirender lokal setara.
const displayModels = computed(() => {
  const models = builtInModels.value;
  if (providerAlias.value !== "qd" && providerAlias.value !== "qdcn") return models;
  const names = new Map(
    previewCustomModels.value
      .filter(
        (model) =>
          model.providerAlias === providerAlias.value &&
          getModelKind(model, "llm") === "llm" &&
          model.name &&
          model.name !== model.id,
      )
      .map((model) => [model.id, model.name]),
  );
  return models.map((model) => (names.has(model.id) ? { ...model, name: names.get(model.id) } : model));
});

const liveCustomModels = ref(null);
async function fetchData() {
  try {
    const [aliasRes, customRes] = await Promise.all([
      fetch("/api/models/alias", { credentials: "same-origin" }),
      fetch("/api/models/custom", { cache: "no-store", credentials: "same-origin" }),
    ]);
    const customData = await customRes.json().catch(() => ({}));
    if (customRes.ok && Array.isArray(customData.models)) liveCustomModels.value = customData.models;
    await aliasRes.json().catch(() => ({}));
  } catch { /* ponytail: preview lokal tetap tampil */ }
}
onMounted(fetchData);
async function handleTestModel(modelId) {
  if (testingModelId.value) return;
  testingModelId.value = modelId;
  try {
    const res = await fetch("/api/models/test", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ model: `${providerAlias.value}/${modelId}`, kind: props.kindFilter }) });
    const data = await res.json().catch(() => ({}));
    modelTestResults.value = { ...modelTestResults.value, [modelId]: data.ok ? "ok" : "error" };
    testError.value = data.ok ? "" : (data.error || "Model not reachable");
  } catch { modelTestResults.value = { ...modelTestResults.value, [modelId]: "error" }; testError.value = "Network error"; }
  finally { testingModelId.value = null; }
}
async function handleAddCustomModel() {
  const id = customModelId.value.trim();
  if (!id) return;
  try {
    const res = await fetch("/api/models/custom", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerAlias: providerAlias.value, id, type: effectiveType.value }) });
    if (res.ok) { showAddCustomModel.value = false; customModelId.value = ""; await fetchData(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
    else { const data = await res.json().catch(() => ({})); testError.value = data.error || "Failed to add custom model"; }
  } catch { testError.value = "Failed to add custom model"; }
}
async function handleDeleteCustomModel(model) {
  try {
    const params = new URLSearchParams({ providerAlias: providerAlias.value, id: model.id, type: getModelKind(model, effectiveType.value) || effectiveType.value });
    const res = await fetch(`/api/models/custom?${params}`, { method: "DELETE", credentials: "same-origin" });
    if (res.ok) { await fetchData(); window.dispatchEvent(new CustomEvent("customModelChanged")); }
    else { const data = await res.json().catch(() => ({})); testError.value = data.error || "Failed to delete custom model"; }
  } catch { testError.value = "Failed to delete custom model"; }
}
</script>

<template>
  <Card>
    <div class="flex items-center justify-between mb-4">
      <h2 class="text-lg font-semibold">Models{{ kindFilter ? ` — ${kindFilter.toUpperCase()}` : "" }}</h2>
    </div>
    <p v-if="testError" class="text-xs text-red-500 mb-3 break-words">{{ testError }}</p>

    <div class="flex flex-wrap gap-3">
      <!-- ModelRow inline asal (ModelsCard.js:13-56): border/icon mengikuti testStatus; FREE badge hanya bila isFree. -->
      <!-- ponytail: ModelRow store ([id]/ModelRow.vue) tidak dipakai di sini — asal ModelsCard mendefinisikan ModelRow lokal sendiri; dirender lokal setara. -->
      <div
        v-for="model in displayModels"
        :key="model.id"
        :class="`group px-3 py-2 rounded-lg border ${modelTestResults[model.id] === 'ok' ? 'border-green-500/40' : modelTestResults[model.id] === 'error' ? 'border-red-500/40' : 'border-border'} hover:bg-sidebar/50`"
      >
        <div class="flex items-center gap-2">
          <span
            class="material-symbols-outlined text-base"
            :style="
              modelTestResults[model.id] === 'ok'
                ? { color: '#22c55e' }
                : modelTestResults[model.id] === 'error'
                  ? { color: '#ef4444' }
                  : undefined
            "
          >{{ modelTestResults[model.id] === "ok" ? "check_circle" : modelTestResults[model.id] === "error" ? "cancel" : "smart_toy" }}</span>
          <div class="flex flex-col gap-1">
            <code class="text-xs text-text-muted font-mono bg-sidebar px-1.5 py-0.5 rounded">{{ providerAlias }}/{{ model.id }}</code>
            <span v-if="model.name" class="text-[9px] text-text-muted/70 italic pl-1">{{ model.name }}</span>
          </div>
          <div class="relative group/btn">
            <!-- ponytail: test model asal memanggil API -> disabled no-op visual. -->
            <button
              type="button"
              :aria-label="`Test ${providerAlias}/${model.id}`"
               :class="`p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary transition-opacity ${testingModelId === model.id ? 'opacity-100' : 'opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100'}`"
              @click="handleTestModel(model.id)"
            >
              <span
                class="material-symbols-outlined text-sm"
                :style="testingModelId === model.id ? { animation: 'spin 1s linear infinite' } : undefined"
              >{{ testingModelId === model.id ? "progress_activity" : "science" }}</span>
            </button>
            <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
              {{ testingModelId === model.id ? "Testing..." : "Test" }}
            </span>
          </div>
          <div class="relative group/btn">
            <button
              type="button"
              :aria-label="`Copy ${providerAlias}/${model.id}`"
              class="p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary"
              @click="copy(`${providerAlias}/${model.id}`, `model-${model.id}`)"
            >
              <span class="material-symbols-outlined text-sm">{{ copied === `model-${model.id}` ? "check" : "content_copy" }}</span>
            </button>
            <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
              {{ copied === `model-${model.id}` ? "Copied!" : "Copy" }}
            </span>
          </div>
          <span v-if="model.isFree" class="text-[10px] font-bold text-green-700 dark:text-green-400 bg-green-500/10 px-1.5 py-0.5 rounded">FREE</span>
        </div>
      </div>

      <div
        v-for="model in myCustomModels"
        :key="`${model.id}-${model.type}`"
        :class="`group px-3 py-2 rounded-lg border ${modelTestResults[model.id] === 'ok' ? 'border-green-500/40' : modelTestResults[model.id] === 'error' ? 'border-red-500/40' : 'border-border'} hover:bg-sidebar/50`"
      >
        <div class="flex items-center gap-2">
          <span
            class="material-symbols-outlined text-base"
            :style="
              modelTestResults[model.id] === 'ok'
                ? { color: '#22c55e' }
                : modelTestResults[model.id] === 'error'
                  ? { color: '#ef4444' }
                  : undefined
            "
          >{{ modelTestResults[model.id] === "ok" ? "check_circle" : modelTestResults[model.id] === "error" ? "cancel" : "smart_toy" }}</span>
          <div class="flex flex-col gap-1">
            <code class="text-xs text-text-muted font-mono bg-sidebar px-1.5 py-0.5 rounded">{{ providerAlias }}/{{ model.id }}</code>
            <span v-if="model.name" class="text-[9px] text-text-muted/70 italic pl-1">{{ model.name }}</span>
          </div>
          <div class="relative group/btn">
            <!-- ponytail: test model asal memanggil API -> disabled no-op visual. -->
            <button
              type="button"
              :aria-label="`Test ${providerAlias}/${model.id}`"
               :class="`p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary transition-opacity ${testingModelId === model.id ? 'opacity-100' : 'opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100'}`"
              @click="handleTestModel(model.id)"
            >
              <span
                class="material-symbols-outlined text-sm"
                :style="testingModelId === model.id ? { animation: 'spin 1s linear infinite' } : undefined"
              >{{ testingModelId === model.id ? "progress_activity" : "science" }}</span>
            </button>
            <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
              {{ testingModelId === model.id ? "Testing..." : "Test" }}
            </span>
          </div>
          <div class="relative group/btn">
            <button
              type="button"
              :aria-label="`Copy ${providerAlias}/${model.id}`"
              class="p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary"
              @click="copy(`${providerAlias}/${model.id}`, `model-${model.id}`)"
            >
              <span class="material-symbols-outlined text-sm">{{ copied === `model-${model.id}` ? "check" : "content_copy" }}</span>
            </button>
            <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
              {{ copied === `model-${model.id}` ? "Copied!" : "Copy" }}
            </span>
          </div>
          <!-- ponytail: delete custom model asal memanggil API -> disabled no-op visual. -->
          <button
            type="button"
            :aria-label="`Remove ${providerAlias}/${model.id}`"
            class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100 transition-opacity ml-auto"
            title="Remove custom model"
            @click="handleDeleteCustomModel(model)"
          >
            <span class="material-symbols-outlined text-sm">close</span>
          </button>
        </div>
      </div>

      <button
        type="button"
        class="flex items-center gap-1.5 px-3 py-2 rounded-lg border border-dashed border-black/15 dark:border-white/15 text-xs text-text-muted hover:text-primary hover:border-primary/40 transition-colors"
        @click="showAddCustomModel = true"
      >
        <span class="material-symbols-outlined text-sm">add</span>
        Add Model
      </button>
    </div>
  </Card>

  <!-- AddCustomModelModal inline asal (ModelsCard.js:72-102) -->
  <Modal :is-open="showAddCustomModel" title="Add Custom Model" @close="showAddCustomModel = false">
    <div class="flex flex-col gap-4">
      <div>
        <label for="models-card-custom-model" class="text-xs text-text-muted mb-1 block">Model ID</label>
        <input
          id="models-card-custom-model"
          :value="customModelId"
          class="w-full px-3 py-2 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          placeholder="e.g. tts-1-hd"
          @input="customModelId = $event.target.value"
          @keydown.enter="handleAddCustomModel"
        />
      </div>
      <div class="flex gap-2">
        <!-- ponytail: save custom model asal memanggil API -> disabled no-op; tidak ada fetch, tidak ada sukses palsu. -->
        <Button full-width :disabled="!customModelId.trim()" @click="handleAddCustomModel">Add</Button>
        <Button variant="ghost" full-width @click="showAddCustomModel = false">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
