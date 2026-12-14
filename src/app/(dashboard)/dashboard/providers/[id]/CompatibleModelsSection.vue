<!-- ponytail: port 1:1 dari 9router providers/[id]/CompatibleModelsSection.js. Add/import/test asal memanggil API -> lokal no-op (tidak ada fetch); copy lokal dipertahankan. -->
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

// ponytail: getProviderCustomModelRows asal dari shared util; di sini derivasi lokal kecil setara.
const allModels = computed(() => {
  const rows = [];
  for (const m of props.customModels || []) {
    if (m.providerAlias !== props.providerStorageAlias) continue;
    if ((m.kind || m.type || "llm") !== "llm") continue;
    rows.push({ id: m.id, alias: undefined, source: "custom" });
  }
  for (const [alias, full] of Object.entries(props.modelAliases || {})) {
    if (!String(full).startsWith(`${props.providerStorageAlias}/`)) continue;
    const id = String(full).slice(props.providerStorageAlias.length + 1);
    if (rows.some((r) => r.id === id)) continue;
    rows.push({ id, alias, source: "alias" });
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
const duplicateError = ref("");
const canImport = computed(() => (props.connections || []).some((conn) => conn.isActive !== false));

// ponytail: add/import asal memanggil API -> no-op visual; validasi duplikat lokal dipertahankan.
function handleAdd() {
  duplicateError.value = "";
  if (!newModel.value.trim()) return;
  if (previewModels.value.some((model) => model.id === newModel.value.trim())) {
    duplicateError.value = "Model already exists for this provider.";
    return;
  }
  newModel.value = "";
}
function noop() {}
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
          @input="newModel = $event.target.value; duplicateError = ''"
          @keydown.enter="handleAdd"
        />
      </div>
      <Button size="sm" icon="add" :disabled="!newModel.trim()" @click="handleAdd">
        Add
      </Button>
      <!-- ponytail: Import /models asal memanggil API -> disabled no-op visual. -->
      <Button size="sm" variant="secondary" icon="download" disabled @click="noop">
        Import from /models
      </Button>
    </div>
    <p v-if="duplicateError" class="text-xs text-red-500">{{ duplicateError }}</p>

    <p v-if="!canImport" class="text-xs text-text-muted">
      Add a connection to enable importing models.
    </p>

    <div class="flex flex-col gap-3">
      <div
        v-for="row in previewModels"
        :key="`${row.source}-${providerStorageAlias}/${row.id}`"
        class="flex items-center gap-3 p-3 rounded-lg border border-border hover:bg-sidebar/50"
      >
        <span class="material-symbols-outlined text-base text-text-muted">smart_toy</span>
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
          </div>
        </div>
        <!-- ponytail: delete asal memanggil API -> no-op visual. -->
        <button type="button" class="p-1 hover:bg-red-50 rounded text-red-500" title="Remove model" @click="row.source === 'custom' ? onDeleteCustomModel(row.id) : onDeleteAlias(row.alias)">
          <span class="material-symbols-outlined text-sm">delete</span>
        </button>
      </div>
    </div>
  </div>
</template>
