<!-- ponytail: port 1:1 dari 9router providers/[id]/PassthroughModelsSection.js. Add/delete/test asal memanggil API -> lokal no-op (tidak ada fetch); copy lokal dipertahankan. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";

const props = defineProps({
  providerAlias: { type: String, required: true },
  modelAliases: { type: Object, required: true },
  customModels: { type: Array, default: () => [] },
  copied: { type: String, default: undefined },
  onCopy: { type: Function, required: true },
  onDeleteAlias: { type: Function, required: true },
  onAddCustomModel: { type: Function, required: true },
  onDeleteCustomModel: { type: Function, required: true },
});

// ponytail: getProviderCustomModelRows asal dari shared util; di sini derivasi lokal kecil setara.
const allModels = computed(() => {
  const rows = [];
  for (const m of props.customModels || []) {
    if (m.providerAlias !== props.providerAlias) continue;
    if ((m.kind || m.type || "llm") !== "llm") continue;
    rows.push({ id: m.id, fullModel: `${props.providerAlias}/${m.id}`, alias: undefined, source: "custom" });
  }
  for (const [alias, full] of Object.entries(props.modelAliases || {})) {
    if (!String(full).startsWith(`${props.providerAlias}/`)) continue;
    if (rows.some((r) => r.fullModel === full)) continue;
    rows.push({ id: String(full).slice(props.providerAlias.length + 1), fullModel: full, alias, source: "alias" });
  }
  return rows;
});

const newModel = ref("");
const duplicateError = ref("");

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModels = computed(() =>
  allModels.value.length
    ? allModels.value
    : [
        { id: "anthropic/claude-3-opus", fullModel: `${props.providerAlias}/anthropic/claude-3-opus`, alias: undefined, source: "custom" },
        { id: "openai/gpt-4o", fullModel: `${props.providerAlias}/openai/gpt-4o`, alias: undefined, source: "custom" },
      ],
);

// ponytail: add/delete asal memanggil API -> no-op visual; validasi duplikat lokal dipertahankan.
function handleAdd() {
  duplicateError.value = "";
  if (!newModel.value.trim()) return;
  if (previewModels.value.some((model) => model.id === newModel.value.trim())) {
    duplicateError.value = "Model already exists for this provider.";
    return;
  }
  newModel.value = "";
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <p class="text-sm text-text-muted">
      OpenRouter supports any model. Add models and create aliases for quick access.
    </p>

    <div class="flex items-end gap-2">
      <div class="flex-1">
        <label for="new-model-input" class="text-xs text-text-muted mb-1 block">Model ID (from OpenRouter)</label>
        <input
          id="new-model-input"
          type="text"
          :value="newModel"
          placeholder="anthropic/claude-3-opus"
          class="w-full px-3 py-2 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          @input="newModel = $event.target.value; duplicateError = ''"
          @keydown.enter="handleAdd"
        />
      </div>
      <Button size="sm" icon="add" :disabled="!newModel.trim()" @click="handleAdd">
        Add
      </Button>
    </div>
    <p v-if="duplicateError" class="text-xs text-red-500">{{ duplicateError }}</p>

    <div class="flex flex-col gap-3">
      <div
        v-for="row in previewModels"
        :key="`${row.source}-${row.fullModel}`"
        class="flex items-center gap-3 p-3 rounded-lg border border-border hover:bg-sidebar/50"
      >
        <span class="material-symbols-outlined text-base text-text-muted">smart_toy</span>
        <div class="flex-1 min-w-0">
          <p class="text-sm font-medium truncate">{{ row.id }}</p>
          <div class="flex items-center gap-1 mt-1">
            <code class="text-xs text-text-muted font-mono bg-sidebar px-1.5 py-0.5 rounded">{{ row.fullModel }}</code>
            <div class="relative group/btn">
              <button type="button" class="p-0.5 hover:bg-sidebar rounded text-text-muted hover:text-primary" @click="onCopy(row.fullModel, `model-${row.id}`)">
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
