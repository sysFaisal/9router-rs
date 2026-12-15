<!-- ponytail: port 1:1 dari 9router src/shared/components/ComboFormModal.js. Add Model membuka ModelSelectModal shared (activeProviders/modelAliases/kindFilter/addedModelValues/closeOnSelect=false) dengan onSelect/onDeselect/onSelectBatch/onDeselectBatch seperti upstream; alias dimuat GET /api/models/alias saat dibuka bila prop kosong. Save meneruskan pilihan via emit `save` (kontrak Vue lokal). -->
<script setup>
import { computed, reactive, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Button from "@/shared/components/Button.vue";
import ModelSelectModal from "@/shared/components/ModelSelectModal.vue";
import { translate } from "@/i18n/runtime.js";

const VALID_NAME_REGEX = /^[a-zA-Z0-9_.\-]+$/;

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  combo: { type: Object, default: null },
  activeProviders: { type: Array, default: () => [] },
  modelAliases: { type: Object, default: () => ({}) },
  kindFilter: { type: String, default: null },
  forcePrefix: { type: String, default: "" },
  title: { type: String, default: undefined },
});

const emit = defineEmits(["close", "save", "update:isOpen"]);

const showModelSelect = ref(false);
const fetchedAliases = ref({});

const name = ref("");
const models = reactive([]);
const saving = ref(false);
const nameError = ref("");
const editing = reactive({});
const drafts = reactive({});

const isEdit = computed(() => !!props.combo);
const modalTitle = computed(() => props.title || (isEdit.value ? "Edit Combo" : "Create Combo"));

function initForm() {
  const combo = props.combo;
  const prefix = props.forcePrefix || "";
  name.value = combo?.name
    ? prefix && combo.name.startsWith(prefix)
      ? combo.name.slice(prefix.length)
      : combo.name
    : "";
  models.splice(0, models.length, ...(combo?.models || []));
  for (const key of Object.keys(editing)) delete editing[key];
  for (const key of Object.keys(drafts)) delete drafts[key];
  models.forEach((model, index) => {
    drafts[index] = model;
  });
  nameError.value = "";
  saving.value = false;
}

watch(
  () => [props.isOpen, props.combo],
  () => {
    if (!props.isOpen) return;
    initForm();
    if (!Object.keys(props.modelAliases || {}).length) {
      fetch("/api/models/alias", { credentials: "same-origin" })
        .then((r) => (r.ok ? r.json() : null))
        .then((d) => { if (d) fetchedAliases.value = d.aliases || {}; })
        .catch(() => {});
    }
  },
  { immediate: true },
);

const pickerAliases = computed(() => (Object.keys(props.modelAliases || {}).length ? props.modelAliases : fetchedAliases.value));

function handleAddModel(model) {
  const value = model?.value;
  if (value && !models.includes(value)) models.push(value);
}
function handleDeselectModel(model) {
  const value = model?.value;
  const idx = models.indexOf(value);
  if (idx !== -1) models.splice(idx, 1);
}
function handleSelectBatch(items) {
  const vals = (items || []).map((m) => m?.value || m?.name || m).filter(Boolean);
  models.splice(0, models.length, ...new Set([...models, ...vals]));
}
function handleDeselectBatch(items) {
  const vals = new Set((items || []).map((m) => m?.value || m?.name || m).filter(Boolean));
  models.splice(0, models.length, ...models.filter((m) => !vals.has(m)));
}

function validateName(value) {
  if (!value.trim()) {
    nameError.value = "Name is required";
    return false;
  }
  const full = (props.forcePrefix || "") + value;
  if (!VALID_NAME_REGEX.test(full)) {
    nameError.value = "Only letters, numbers, -, _ and . allowed";
    return false;
  }
  nameError.value = "";
  return true;
}

function handleNameChange(value) {
  let next = value ?? "";
  const prefix = props.forcePrefix || "";
  if (prefix && next.startsWith(prefix)) next = next.slice(prefix.length);
  name.value = next;
  if (next) validateName(next);
  else nameError.value = "";
}

function startEdit(index) {
  drafts[index] = models[index];
  editing[index] = true;
}

function commitEdit(index) {
  const trimmed = String(drafts[index] ?? "").trim();
  if (trimmed && trimmed !== models[index]) models[index] = trimmed;
  else drafts[index] = models[index];
  editing[index] = false;
}

function cancelEdit(index) {
  drafts[index] = models[index];
  editing[index] = false;
}

function handleEditKeydown(event, index) {
  if (event.key === "Enter") commitEdit(index);
  if (event.key === "Escape") cancelEdit(index);
}

function handleRemoveModel(index) {
  models.splice(index, 1);
}

function handleMoveUp(index) {
  if (index === 0) return;
  const a = [...models];
  [a[index - 1], a[index]] = [a[index], a[index - 1]];
  models.splice(0, models.length, ...a);
}

function handleMoveDown(index) {
  if (index === models.length - 1) return;
  const a = [...models];
  [a[index], a[index + 1]] = [a[index + 1], a[index]];
  models.splice(0, models.length, ...a);
}

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: Save asal meneruskan pilihan ke callback pemakai (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `save` lokal; pemakai slice statis tidak menyimpan apa pun.
async function handleSave() {
  if (!validateName(name.value)) return;
  saving.value = true;
  emit("save", { name: (props.forcePrefix || "") + name.value.trim(), models: [...models] });
  saving.value = false;
}
</script>

<template>
  <Modal :is-open="isOpen" :title="modalTitle" @close="onClose">
    <div class="flex flex-col gap-3">
      <div>
        <template v-if="forcePrefix">
          <label class="text-sm font-medium mb-1 block">Combo Name</label>
          <div class="flex items-stretch">
            <span class="inline-flex items-center px-2 rounded-l border border-r-0 border-black/10 dark:border-white/10 bg-black/[0.04] dark:bg-white/[0.04] text-text-muted font-mono text-sm">{{ forcePrefix }}</span>
            <input
              :value="name"
              placeholder="my-combo"
              class="flex-1 min-w-0 rounded-r border border-black/10 dark:border-white/10 bg-white dark:bg-black/20 px-2 py-1.5 font-mono text-sm outline-none focus:border-primary"
              @input="handleNameChange($event.target.value)"
            />
          </div>
          <p v-if="nameError" class="text-[11px] text-red-500 mt-0.5">{{ nameError }}</p>
        </template>
        <Input
          v-else
          :model-value="name"
          label="Combo Name"
          placeholder="my-combo"
          :error="nameError || undefined"
          @input="handleNameChange($event.target.value)"
        />
        <p class="text-[10px] text-text-muted mt-0.5">
          <template v-if="forcePrefix">{{ translate("Auto-prefixed with") }} "{{ forcePrefix }}". </template>{{ translate("Only letters, numbers, -, _ and . allowed") }}
        </p>
      </div>

      <div>
        <label class="text-sm font-medium mb-1.5 block">Models</label>
        <div
          v-if="models.length === 0"
          class="text-center py-4 border border-dashed border-black/10 dark:border-white/10 rounded-lg bg-black/[0.01] dark:bg-white/[0.01]"
        >
          <span class="material-symbols-outlined text-text-muted text-xl mb-1">layers</span>
          <p class="text-xs text-text-muted">No models added yet</p>
        </div>
        <div v-else class="flex max-h-[55vh] min-w-0 flex-col gap-1 overflow-y-auto sm:max-h-[350px]">
          <div
            v-for="(model, index) in models"
            :key="index"
            class="group flex min-w-0 items-center gap-1.5 rounded-md bg-black/[0.02] px-2 py-1 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/5"
          >
            <span class="text-[10px] font-medium text-text-muted w-3 text-center shrink-0">{{ index + 1 }}</span>
            <input
              v-if="editing[index]"
              v-model="drafts[index]"
              autofocus
              class="min-w-0 flex-1 rounded border border-brand-500/40 bg-white px-1.5 py-0.5 font-mono text-xs text-text-main outline-none dark:bg-black/20"
              @blur="commitEdit(index)"
              @keydown="handleEditKeydown($event, index)"
            />
            <div
              v-else
              class="min-w-0 flex-1 cursor-text truncate rounded px-1.5 py-0.5 font-mono text-xs text-text-main hover:bg-black/5 dark:hover:bg-white/5"
              title="Click to edit"
              @click="startEdit(index)"
            >{{ model }}</div>
            <div class="flex shrink-0 items-center gap-0.5">
              <button
                type="button"
                :disabled="index === 0"
                title="Move up"
                :class="index === 0 ? 'p-0.5 rounded text-text-muted/20 cursor-not-allowed' : 'p-0.5 rounded text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5'"
                @click="handleMoveUp(index)"
              >
                <span class="material-symbols-outlined text-[12px]">arrow_upward</span>
              </button>
              <button
                type="button"
                :disabled="index === models.length - 1"
                title="Move down"
                :class="index === models.length - 1 ? 'p-0.5 rounded text-text-muted/20 cursor-not-allowed' : 'p-0.5 rounded text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5'"
                @click="handleMoveDown(index)"
              >
                <span class="material-symbols-outlined text-[12px]">arrow_downward</span>
              </button>
            </div>
            <button
              type="button"
              title="Remove"
              class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 transition-all"
              @click="handleRemoveModel(index)"
            >
              <span class="material-symbols-outlined text-[12px]">close</span>
            </button>
          </div>
        </div>
        <button
          type="button"
          class="w-full mt-2 py-2 border border-dashed border-black/10 dark:border-white/10 rounded-lg text-xs text-primary font-medium hover:text-primary hover:border-primary/50 transition-colors flex items-center justify-center gap-1"
          @click="showModelSelect = true"
        >
          <span class="material-symbols-outlined text-[16px]">add</span>
          Add Model
        </button>
        <slot name="model-picker" />
      </div>

      <div class="flex flex-col gap-2 pt-1 sm:flex-row">
        <Button variant="ghost" full-width size="sm" @click="onClose">Cancel</Button>
        <Button full-width size="sm" :disabled="!name.trim() || !!nameError || saving" @click="handleSave">
          {{ saving ? "Saving..." : isEdit ? "Save" : "Create" }}
        </Button>
      </div>
    </div>
  </Modal>

  <ModelSelectModal
    :is-open="showModelSelect"
    title="Add Model to Combo"
    :close-on-select="false"
    :active-providers="activeProviders"
    :model-aliases="pickerAliases"
    :kind-filter="kindFilter"
    :added-model-values="models"
    @select="handleAddModel"
    @deselect="handleDeselectModel"
    @select-batch="handleSelectBatch"
    @deselect-batch="handleDeselectBatch"
    @close="showModelSelect = false"
    @update:is-open="showModelSelect = $event"
  />
</template>
