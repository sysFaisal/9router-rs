<!-- ponytail: port 1:1 dari 9router endpoint/components/KeyAccessControls.js. ModelSelectModal shared (src/shared/components/ModelSelectModal.vue) membangun katalog penuh buildModelGroups dari activeProviders; picker lokal dipertahankan karena hanya 5 previewModels (2 combo + 3 model value/label) yang tersedia tanpa data baru, sehingga daftar/tampilan picker tidak berubah. onChange di slice statis hanya no-op lokal (tidak ada fetch). -->
<script setup>
import { computed, ref } from "vue";
import Toggle from "@/shared/components/Toggle.vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Button from "@/shared/components/Button.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewModels = [
  { value: "best-coding-combo", label: "best-coding-combo" },
  { value: "fast-combo", label: "fast-combo" },
  { value: "cc/claude-sonnet-4-5", label: "cc/claude-sonnet-4-5" },
  { value: "oc/mimo-v2.6-flash-free", label: "oc/mimo-v2.6-flash-free" },
  { value: "openai/gpt-5", label: "openai/gpt-5" },
];

const props = defineProps({
  apiKey: { type: Object, required: true },
  inline: { type: Boolean, default: false },
});

const emit = defineEmits(["change", "request-restrict"]);

const pickerOpen = ref(false);
const pickerSearch = ref("");

const access = computed(() => props.apiKey.access || { restricted: false, allow: [] });
const filteredModels = computed(() => {
  const q = pickerSearch.value.trim().toLowerCase();
  if (!q) return previewModels;
  return previewModels.filter((m) => m.value.toLowerCase().includes(q));
});

function setAllow(allow) {
  emit("change", { restricted: true, allow });
}

function add(entry) {
  const value = entry?.value;
  if (value && !access.value.allow.some((e) => e.toLowerCase() === value.toLowerCase())) {
    setAllow([...access.value.allow, value]);
  }
}

function remove(value) {
  const found = access.value.allow.find((e) => e.toLowerCase() === String(value).toLowerCase());
  if (found) setAllow(access.value.allow.filter((e) => e !== found));
}

function onToggleChange(checked) {
  if (checked) {
    emit("request-restrict");
  } else {
    emit("change", { restricted: false, allow: access.value.allow });
  }
}
</script>

<template>
  <div :class="inline ? '' : 'mt-2'" data-testid="key-access">
    <Toggle
      size="sm"
      :checked="access.restricted"
      label="Restrict access"
      @change="onToggleChange"
    />
    <div v-if="access.restricted" class="mt-2 flex flex-wrap items-center gap-1.5">
      <span v-if="access.allow.length === 0" class="text-xs text-orange-500">No combos or models allowed — this key can call nothing.</span>
      <span
        v-for="entry in access.allow"
        :key="entry"
        class="flex items-center gap-1 rounded-xl border border-brand-500/30 bg-brand-500/10 px-2 py-0.5 font-mono text-xs text-text-main"
      >
        {{ entry }}
        <button
          type="button"
          class="rounded text-text-muted hover:text-red-500"
          :title="`Remove ${entry}`"
          :aria-label="`Remove ${entry}`"
          @click="remove(entry)"
        >
          <span class="material-symbols-outlined leading-none" style="font-size: 12px">close</span>
        </button>
      </span>
      <button
        type="button"
        class="flex items-center gap-0.5 rounded-xl border border-dashed border-black/10 px-2 py-0.5 text-xs font-medium text-primary hover:border-brand-500/50 dark:border-white/10"
        @click="pickerOpen = true"
      >
        <span class="material-symbols-outlined leading-none" style="font-size: 14px">add</span>
        Add combo or model
      </button>
    </div>

    <!-- ponytail: ModelSelectModal shared Vue memakai katalog buildModelGroups penuh dari activeProviders (asal memuat koneksi via API saat modal dibuka); picker preview lokal di bawah dipertahankan karena hanya 5 model preview (value/label) yang tersedia tanpa data baru, sehingga tampilan tidak berubah. -->
    <Modal
      :is-open="pickerOpen"
      :title="`Allowed for &quot;${apiKey.name || ''}&quot;`"
      size="lg"
      @close="pickerOpen = false"
    >
      <div class="flex flex-col gap-3">
        <Input
          v-model="pickerSearch"
          placeholder="Search combos or models…"
          icon="search"
          aria-label="Search combos or models"
        />
        <div class="flex flex-col gap-1 max-h-[50vh] overflow-y-auto">
          <div
            v-for="model in filteredModels"
            :key="model.value"
            class="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5 hover:bg-black/[0.03] dark:hover:bg-white/[0.05]"
          >
            <span class="font-mono text-sm text-text-main truncate">{{ model.value }}</span>
            <Button
              v-if="access.allow.some((e) => e.toLowerCase() === model.value.toLowerCase())"
              size="sm"
              variant="secondary"
              @click="remove(model.value)"
            >Remove</Button>
            <Button v-else size="sm" variant="ghost" @click="add(model)">Add</Button>
          </div>
          <p v-if="filteredModels.length === 0" class="text-sm text-text-muted text-center py-4">No models match your search.</p>
        </div>
        <div class="flex justify-end">
          <Button variant="ghost" @click="pickerOpen = false">Close</Button>
        </div>
      </div>
    </Modal>
  </div>
</template>
