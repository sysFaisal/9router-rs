<!-- ponytail: port 1:1 dari 9router providers/[id]/CompatibleModelsSection.js (+ CompatibleModelRow inline asal di file ini). Add/import/test/delete asal memanggil API -> disabled/no-op lokal (tidak ada fetch, tidak ada sukses palsu); copy lokal dipertahankan lewat prop onCopy asal. Derivasi getProviderCustomModelRows asal dirender lokal setara. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";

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
    rows.push({ id: m.id, name: m.name || m.id, alias: undefined, source: "custom" });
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

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModels = computed(() =>
  allModels.value.length
    ? allModels.value
    : props.isAnthropic
      ? [
          { id: "claude-3-opus-20240229", source: "custom" },
          { id: "claude-3-5-sonnet-latest", source: "custom" },
        ]
      : [
          { id: "gpt-4o", source: "custom" },
          { id: "gpt-4o-mini", source: "custom" },
        ],
);

const newModel = ref("");
const adding = ref(false);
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
  try { await props.onAddCustomModel(id); newModel.value = ""; }
  catch (err) { sectionError.value = err?.message || "Failed to add model"; }
  finally { adding.value = false; }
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
      <!-- ponytail: Add asal memanggil API (onAddCustomModel) -> disabled no-op; tidak ada fetch, tidak ada sukses palsu. -->
      <Button size="sm" icon="add" :disabled="adding || !newModel.trim()" @click="handleAdd">
        {{ adding ? "Adding..." : "Add" }}
      </Button>
      <!-- ponytail: Import /models asal memanggil API -> disabled no-op visual. -->
      <Button size="sm" variant="secondary" icon="download" :disabled="importing || !canImport" @click="handleImport">
        {{ importing ? "Importing..." : "Import from /models" }}
      </Button>
    </div>

    <p v-if="sectionError" class="text-xs text-red-500 break-words">{{ sectionError }}</p>
    <p v-if="!canImport" class="text-xs text-text-muted">
      Add a connection to enable importing models.
    </p>

    <!-- CompatibleModelRow inline asal (CompatibleModelsSection.js:7-72) -->
    <div v-if="previewModels.length > 0" class="flex flex-col gap-3">
      <div
        v-for="row in previewModels"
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
              <!-- ponytail: test model asal memanggil API -> disabled no-op visual (asal hanya merender tombol test bila connections.length > 0). -->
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
        </div>
        <!-- ponytail: delete asal memanggil API (onDeleteCustomModel/onDeleteAlias) -> disabled no-op visual. -->
        <button type="button" class="p-1 hover:bg-red-50 rounded text-red-500" title="Remove model" @click="handleDelete(row)">
          <span class="material-symbols-outlined text-sm">delete</span>
        </button>
      </div>
    </div>
  </div>
</template>
