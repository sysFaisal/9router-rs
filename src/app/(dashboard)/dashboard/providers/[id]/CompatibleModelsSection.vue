<!-- ponytail: port 1:1 dari 9router providers/[id]/CompatibleModelsSection.js (+ CompatibleModelRow inline asal di file ini). Add/import/test/delete memanggil API nyata (parent callbacks/fetch lokal, error apa adanya); copy lokal dipertahankan lewat prop onCopy asal. Derivasi getProviderCustomModelRows asal dirender lokal setara. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Toggle from "@/shared/components/Toggle.vue";

// caps user-declared per model; dibaca balik resolver runtime (vision/reasoning).
const CAPACITY_META = {
  vision: { label: "Vision", desc: "Supports image input", title: "Kirim gambar ke model ini" },
  reasoning: { label: "Thinking", desc: "Supports reasoning / thinking", title: "Izinkan reasoning_effort / thinking" },
};

// Format thinking yang dikenali thinkingUnified/capabilities. Kosong = ikut
// default provider (tabel statis / heuristik nama).
const THINKING_FORMATS = [
  "openai",
  "claude-adaptive",
  "claude-budget",
  "gemini-budget",
  "gemini-level",
  "deepseek",
  "kimi",
  "zai",
  "qwen",
  "minimax",
  "nous",
  "hunyuan",
  "step",
  "commandcode",
];

const props = defineProps({
  providerStorageAlias: { type: String, required: true },
  providerDisplayAlias: { type: String, required: true },
  modelAliases: { type: Object, required: true },
  customModels: { type: Array, default: () => [] },
  copied: { type: String, default: undefined },
  onCopy: { type: Function, required: true },
  onDeleteAlias: { type: Function, required: true },
  onAddCustomModel: { type: Function, required: true },
  onDeleteCustomModel: { type: Function, required: true },
  connections: { type: Array, required: true },
  isAnthropic: { type: Boolean, default: false },
});

// ponytail: getProviderCustomModelRows asal dari shared util; di sini derivasi lokal kecil setara (type "llm", dedupe vs built-in kosong).
const allModels = computed(() => {
  const rows = [];
  const seen = new Set();
  for (const m of props.customModels || []) {
    if (!m?.id || m.providerAlias !== props.providerStorageAlias) continue;
    if ((m.kind || m.type || "llm") !== "llm") continue;
    const fullModel = `${props.providerStorageAlias}/${m.id}`;
    if (seen.has(fullModel)) continue;
    seen.add(fullModel);
    rows.push({ id: m.id, name: m.name || m.id, alias: undefined, source: "custom", caps: m.caps });
  }
  for (const [alias, full] of Object.entries(props.modelAliases || {})) {
    if (typeof full !== "string" || !full.startsWith(`${props.providerStorageAlias}/`)) continue;
    const id = full.slice(props.providerStorageAlias.length + 1);
    if (!id || seen.has(full)) continue;
    seen.add(full);
    rows.push({ id, alias, source: "legacyAlias" });
  }
  return rows;
});

// ponytail: baris hanya dari props (customModels/modelAliases nyata dari parent); kosong bila tidak ada.
const displayModels = allModels;

const newModel = ref("");
const adding = ref(false);
const thinkingFormat = ref("");
// Hanya key yang disentuh user yang dikirim: default (false) tetap berarti
// "tidak dideklarasikan", bukan memaksa text-only.
const caps = ref({ vision: false, reasoning: false });
const capsTouched = ref({ vision: false, reasoning: false });
function setCap(key, value) {
  caps.value[key] = value;
  capsTouched.value[key] = true;
}
const capsToSend = () => {
  const out = {};
  for (const key of Object.keys(caps.value)) if (capsTouched.value[key]) out[key] = caps.value[key];
  return Object.keys(out).length ? out : undefined;
};
const importing = ref(false);
const testingModelId = ref(null);
const modelTestResults = ref({});

const canImport = computed(() => (props.connections || []).some((conn) => conn.isActive !== false));

const sectionError = ref("");
async function handleTest(row) {
  if (testingModelId.value || !row?.id) return;
  testingModelId.value = row.id; sectionError.value = "";
  try {
    const res = await fetch("/api/models/test", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ model: `${props.providerStorageAlias}/${row.id}` }) });
    const data = await res.json().catch(() => ({}));
    modelTestResults.value = { ...modelTestResults.value, [row.id]: data.ok ? "ok" : "error" };
    sectionError.value = data.ok ? "" : (data.error || "Model not reachable");
  } catch { modelTestResults.value = { ...modelTestResults.value, [row.id]: "error" }; sectionError.value = "Network error"; }
  finally { testingModelId.value = null; }
}
async function handleAdd() {
  const id = newModel.value.trim();
  if (!id || adding.value) return;
  adding.value = true; sectionError.value = "";
  try {
    const declared = capsToSend();
    const payload = thinkingFormat.value
      ? { ...(declared || {}), thinkingFormat: thinkingFormat.value }
      : declared;
    await props.onAddCustomModel(id, payload);
    newModel.value = "";
    thinkingFormat.value = "";
    caps.value = { vision: false, reasoning: false };
    capsTouched.value = { vision: false, reasoning: false };
  }
  catch (err) { sectionError.value = err?.message || "Failed to add model"; }
  finally { adding.value = false; }
}
async function handleToggleCap(row, key) {
  if (row?.source !== "custom") return;
  const next = { ...(row.caps || {}), [key]: !(row.caps?.[key] === true) };
  try { await props.onAddCustomModel(row.id, next); }
  catch (err) { sectionError.value = err?.message || "Failed to update capabilities"; }
}
async function handleSetCap(row, key, value) {
  if (row?.source !== "custom") return;
  const next = { ...(row.caps || {}), [key]: value };
  try { await props.onAddCustomModel(row.id, next); }
  catch (err) { sectionError.value = err?.message || "Failed to update capabilities"; }
}
async function handleSetThinkingFormat(row, value) {
  if (row?.source !== "custom") return;
  const next = { ...(row.caps || {}) };
  if (value) next.thinkingFormat = value;
  else delete next.thinkingFormat;
  try { await props.onAddCustomModel(row.id, next); }
  catch (err) { sectionError.value = err?.message || "Failed to update thinking format"; }
}
async function handleImport() {
  const active = (props.connections || []).find((c) => c.isActive !== false);
  if (!active || importing.value) return;
  importing.value = true; sectionError.value = "";
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(active.id)}/models`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { sectionError.value = data.error || "Failed to fetch models"; return; }
    const models = Array.isArray(data.models) ? data.models : [];
    if (!models.length) { sectionError.value = "No models returned"; return; }
    let added = 0;
    for (const m of models) {
      const id = m?.id || m?.name;
      if (!id) continue;
      try { await props.onAddCustomModel(id); added += 1; } catch { /* error shown by parent */ }
    }
    if (!added) sectionError.value = "No models added";
  } catch (err) { sectionError.value = err?.message || "Failed to fetch models"; }
  finally { importing.value = false; }
}
async function handleDelete(row) {
  try {
    if (row.source === "custom") await props.onDeleteCustomModel(row.id);
    else if (row.alias) await props.onDeleteAlias(row.alias);
  } catch (err) { sectionError.value = err?.message || "Failed to delete model"; }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <p class="text-sm text-text-muted">
      Add {{ isAnthropic ? "Anthropic" : "OpenAI" }}-compatible models manually or import them from the /models endpoint.
    </p>

    <div class="flex items-end gap-2 flex-wrap">
      <div class="flex-1 min-w-[240px]">
        <label for="new-compatible-model-input" class="text-xs text-text-muted mb-1 block">Model ID</label>
        <input
          id="new-compatible-model-input"
          type="text"
          :value="newModel"
          :placeholder="isAnthropic ? 'claude-3-opus-20240229' : 'gpt-4o'"
          class="w-full px-3 py-2 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          @input="newModel = $event.target.value"
          @keydown.enter="handleAdd"
        />
      </div>
      <Button size="sm" icon="add" :disabled="adding || !newModel.trim()" @click="handleAdd">
        {{ adding ? "Adding..." : "Add" }}
      </Button>
      <Button size="sm" variant="secondary" icon="download" :disabled="importing || !canImport" @click="handleImport">
        {{ importing ? "Importing..." : "Import from /models" }}
      </Button>
    </div>

    <div class="flex flex-wrap gap-4">
      <Toggle
        v-for="[key, meta] in Object.entries(CAPACITY_META)"
        :key="key"
        :checked="caps[key]"
        :label="meta.label"
        :description="meta.desc"
        :title="meta.title"
        size="sm"
        @update:model-value="setCap(key, $event)"
      />
    </div>

    <div class="flex items-center gap-2">
      <label for="new-compatible-thinking-format" class="text-xs text-text-muted">Thinking format</label>
      <select
        id="new-compatible-thinking-format"
        :value="thinkingFormat"
        class="px-2.5 py-1.5 text-xs rounded-lg border border-border bg-background focus:outline-none focus:border-primary"
        @change="thinkingFormat = $event.target.value"
      >
        <option value="">Auto / provider default</option>
        <option v-for="f in THINKING_FORMATS" :key="f" :value="f">{{ f }}</option>
      </select>
    </div>

    <p v-if="sectionError" class="text-xs text-red-500 break-words">{{ sectionError }}</p>
    <p v-if="!canImport" class="text-xs text-text-muted">
      Add a connection to enable importing models.
    </p>

    <!-- CompatibleModelRow inline asal (CompatibleModelsSection.js:7-72) -->
    <div v-if="displayModels.length > 0" class="flex flex-col gap-3">
      <div
        v-for="row in displayModels"
        :key="`${row.source}-${providerStorageAlias}/${row.id}`"
        :class="`flex items-center gap-3 p-3 rounded-lg border ${modelTestResults[row.id] === 'ok' ? 'border-green-500/40' : modelTestResults[row.id] === 'error' ? 'border-red-500/40' : 'border-border'} hover:bg-sidebar/50`"
      >
        <span
          class="material-symbols-outlined text-base text-text-muted"
          :style="
            modelTestResults[row.id] === 'ok'
              ? { color: '#22c55e' }
              : modelTestResults[row.id] === 'error'
                ? { color: '#ef4444' }
                : undefined
          "
        >{{ modelTestResults[row.id] === "ok" ? "check_circle" : modelTestResults[row.id] === "error" ? "cancel" : "smart_toy" }}</span>
        <div class="flex-1 min-w-0">
          <p class="text-sm font-medium truncate">{{ row.id }}</p>
          <div class="flex items-center gap-1 mt-1">
            <code class="text-xs text-text-muted font-mono bg-sidebar px-1.5 py-0.5 rounded">{{ providerDisplayAlias }}/{{ row.id }}</code>
            <div class="relative group/btn">
              <button type="button" class="p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary" @click="onCopy(`${providerDisplayAlias}/${row.id}`, `model-${row.id}`)">
                <span class="material-symbols-outlined text-sm">{{ copied === `model-${row.id}` ? "check" : "content_copy" }}</span>
              </button>
              <span class="pointer-events-none absolute top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
                {{ copied === `model-${row.id}` ? "Copied!" : "Copy" }}
              </span>
            </div>
            <div v-if="connections.length > 0" class="relative group/btn">
              <button
                type="button"
                :disabled="testingModelId === row.id"
                class="p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary transition-colors"
                @click="handleTest(row)"
              >
                <span
                  class="material-symbols-outlined text-sm"
                  :style="testingModelId === row.id ? { animation: 'spin 1s linear infinite' } : undefined"
                >{{ testingModelId === row.id ? "progress_activity" : "science" }}</span>
              </button>
              <span class="pointer-events-none absolute top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
                {{ testingModelId === row.id ? "Testing..." : "Test" }}
              </span>
            </div>
          </div>
          <div v-if="row.source === 'custom'" class="flex flex-wrap items-center gap-3 mt-1">
            <Toggle
              v-for="[key, meta] in Object.entries(CAPACITY_META)"
              :key="key"
              :model-value="row.caps?.[key] === true"
              :label="meta.label"
              :title="meta.title"
              size="sm"
              @update:model-value="handleToggleCap(row, key)"
            />
            <select
              :value="row.caps?.thinkingFormat || ''"
              :aria-label="`Thinking format for ${row.id}`"
              class="px-2 py-1 text-[11px] rounded-md border border-border bg-background focus:outline-none focus:border-primary"
              @change="handleSetThinkingFormat(row, $event.target.value)"
            >
              <option value="">Thinking: auto</option>
              <option v-for="f in THINKING_FORMATS" :key="f" :value="f">{{ `Thinking: ${f}` }}</option>
            </select>
            <Toggle
              :model-value="row.caps?.thinkingCanDisable !== false"
              label="Can disable"
              title="Izinkan client mematikan thinking"
              size="sm"
              @update:model-value="handleSetCap(row, 'thinkingCanDisable', $event)"
            />
            <Toggle
              :model-value="row.caps?.thinkingEffortSupported === true"
              label="Effort"
              title="Model mendukung reasoning_effort / level"
              size="sm"
              @update:model-value="handleSetCap(row, 'thinkingEffortSupported', $event)"
            />
          </div>
        </div>
        <button type="button" class="p-1 hover:bg-red-50 rounded text-red-500" title="Remove model" @click="handleDelete(row)">
          <span class="material-symbols-outlined text-sm">delete</span>
        </button>
      </div>
    </div>
  </div>
</template>
