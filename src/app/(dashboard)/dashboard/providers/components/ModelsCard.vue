<!-- ponytail: port 1:1 dari 9router providers/components/ModelsCard.js (+ ModelRow/AddCustomModelModal inline asal). Fetch alias/custom/test asal diganti preview lokal; add/delete/test action asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada sukses palsu). ModelRow versi store memakai file lokal [id]/ModelRow.vue. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Modal from "@/shared/components/Modal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import ModelRow from "../[id]/ModelRow.vue";

const props = defineProps({
  providerId: { type: String, required: true },
  kindFilter: { type: String, default: undefined },
  providerAliasOverride: { type: String, default: undefined },
});

const { copied, copy } = useCopyToClipboard();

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
};
const previewAliasByProvider = {
  claude: "cc",
  codex: "cx",
  gemini: "gm",
  anthropic: "anthropic",
  openai: "openai",
};

const showAddCustomModel = ref(false);
const customModelId = ref("");
const customModels = ref([]);

const providerAlias = computed(() => props.providerAliasOverride || previewAliasByProvider[props.providerId] || props.providerId);
const builtInModels = computed(() => previewModelsByProvider[props.providerId] || []);
const myCustomModels = computed(() =>
  customModels.value.filter((m) => !builtInModels.value.some((b) => b.id === m.id)),
);

// ponytail: add/delete/test asal memanggil API -> no-op visual; copy lokal dipertahankan lewat ModelRow.
function noop() {}
function handleSaveCustomModel() {
  const id = customModelId.value.trim();
  if (!id) return;
  customModels.value = [...customModels.value, { id }];
  customModelId.value = "";
  showAddCustomModel.value = false;
}
</script>

<template>
  <Card>
    <div class="flex items-center justify-between mb-4">
      <h2 class="text-lg font-semibold">Models{{ kindFilter ? ` — ${kindFilter.toUpperCase()}` : "" }}</h2>
    </div>

    <div class="flex flex-wrap gap-3">
      <ModelRow
        v-for="model in builtInModels"
        :key="model.id"
        :model="model"
        :full-model="`${providerAlias}/${model.id}`"
        :copied="copied"
        :on-copy="copy"
        :is-free="!!model.isFree"
        :on-test="noop"
      />
      <ModelRow
        v-for="model in myCustomModels"
        :key="`${model.id}-${kindFilter || 'llm'}`"
        :model="{ id: model.id, name: model.name }"
        :full-model="`${providerAlias}/${model.id}`"
        :copied="copied"
        :on-copy="copy"
        :on-delete-alias="noop"
        :on-test="noop"
        is-custom
      />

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
          @keydown.enter="handleSaveCustomModel"
        />
      </div>
      <div class="flex gap-2">
        <Button full-width :disabled="!customModelId.trim()" @click="handleSaveCustomModel">Add</Button>
        <Button variant="ghost" full-width @click="showAddCustomModel = false">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
