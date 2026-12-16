<!-- ponytail: port 1:1 dari 9router cli-tools/components/ApiKeySelect.js. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import { readKeyPresets, deleteKeyPreset, subscribeKeyPresets } from "./cliEndpointPresets.vue";

const props = defineProps({
  modelValue: { type: String, default: undefined },
  value: { type: String, default: "" },
  apiKeys: { type: Array, default: () => [] },
  className: { type: String, default: "" },
});

const emit = defineEmits(["update:modelValue", "update:value", "change"]);

const currentValue = computed(() => (props.modelValue !== undefined ? props.modelValue : props.value));

function onChange(key) {
  emit("update:modelValue", key);
  emit("update:value", key);
  emit("change", key);
}

const savedKeys = ref([]);
const pickerOpen = ref(false);
const draftKey = ref("");
const showDraft = ref(false);
let unsubscribe = null;

onMounted(() => {
  const sync = () => { savedKeys.value = readKeyPresets(); };
  sync();
  unsubscribe = subscribeKeyPresets(sync);
});

onBeforeUnmount(() => { unsubscribe?.(); });

watch(pickerOpen, (open) => {
  if (open) {
    draftKey.value = "";
    showDraft.value = false;
  }
});

const mask = (key) => {
  if (!key) return "";
  return key.length <= 12 ? "••••" : `${key.slice(0, 6)}…${key.slice(-4)}`;
};

const selected = computed(() => props.apiKeys.find((key) => key.key === currentValue.value) || savedKeys.value.find((preset) => preset.key === currentValue.value));
const selectedLabel = computed(() =>
  currentValue.value
    ? selected.value?.name
      ? `${selected.value.name} · ${mask(currentValue.value)}`
      : mask(currentValue.value)
    : "Select API key",
);

function choose(key) {
  onChange(key);
  pickerOpen.value = false;
}

function useCustom() {
  const key = draftKey.value.trim();
  if (key) choose(key);
}

function removeSaved(name) {
  deleteKeyPreset(name);
  if (savedKeys.value.some((preset) => preset.name === name && preset.key === currentValue.value)) {
    onChange("");
  }
}
</script>

<template>
  <div :class="className">
    <button
      type="button"
      @click="pickerOpen = true"
      aria-haspopup="dialog"
      :aria-expanded="pickerOpen"
      :aria-label="`API key: ${selectedLabel}`"
      class="flex h-9 w-full min-w-0 items-center justify-between gap-2 rounded-full px-3 text-left text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
    >
      <span :class="`min-w-0 truncate font-mono ${currentValue ? '' : 'text-text-muted'}`">{{ selectedLabel }}</span>
      <span class="material-symbols-outlined shrink-0 text-text-muted" style="font-size: 14px">expand_more</span>
    </button>

    <Modal :is-open="pickerOpen" title="Select API Key" size="md" @close="pickerOpen = false">
      <div class="flex flex-col gap-1.5">
        <button
          v-for="key in apiKeys"
          :key="key.key"
          type="button"
          @click="choose(key.key)"
          :aria-pressed="currentValue === key.key"
          :class="`flex items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-xs transition-colors ${currentValue === key.key ? 'bg-primary/10 text-primary' : 'text-text-main hover:bg-surface-2'}`"
        >
          <span class="min-w-0 truncate font-mono">{{ key.name ? `${key.name} · ` : "" }}{{ mask(key.key) }}</span>
          <span v-if="currentValue === key.key" class="material-symbols-outlined text-[16px]">check</span>
        </button>

        <div v-for="preset in savedKeys" :key="preset.name" class="flex items-center gap-1">
          <button
            type="button"
            @click="choose(preset.key)"
            :aria-pressed="currentValue === preset.key"
            :class="`flex min-w-0 flex-1 items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-xs transition-colors ${currentValue === preset.key ? 'bg-primary/10 text-primary' : 'text-text-main hover:bg-surface-2'}`"
          >
            <span class="min-w-0 truncate font-mono">{{ preset.name ? `${preset.name} · ` : "" }}{{ mask(preset.key) }}</span>
            <span v-if="currentValue === preset.key" class="material-symbols-outlined text-[16px]">check</span>
          </button>
          <button
            type="button"
            @click="removeSaved(preset.name)"
            title="Delete saved key"
            aria-label="Delete saved key"
            class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500"
          >
            <span class="material-symbols-outlined" style="font-size: 16px">delete</span>
          </button>
        </div>

        <p v-if="apiKeys.length === 0 && savedKeys.length === 0" class="px-1 py-1 text-xs text-text-muted">No saved keys yet — paste a custom key below.</p>

        <div class="mt-2 rounded-2xl border border-border bg-surface-2/50 p-3">
          <p class="text-xs font-medium text-text-main">Use a custom key</p>
          <p id="custom-key-help" class="mt-0.5 text-xs text-text-muted">Paste a key that is not in the list.</p>
          <div class="mt-2 flex items-center gap-2">
            <div class="relative min-w-0 flex-1">
              <input
                v-model="draftKey"
                :type="showDraft ? 'text' : 'password'"
                placeholder="sk-..."
                aria-label="Custom API key"
                aria-describedby="custom-key-help"
                autocomplete="off"
                spellcheck="false"
                class="h-9 w-full rounded-full pl-3 pr-10 font-mono text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
                @keydown.enter="useCustom"
              />
              <button
                type="button"
                @click="showDraft = !showDraft"
                :aria-label="showDraft ? 'Hide custom API key' : 'Show custom API key'"
                class="absolute right-1 top-1/2 flex size-7 -translate-y-1/2 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/5 hover:text-text-main dark:hover:bg-white/8"
              >
                <span class="material-symbols-outlined" style="font-size: 16px">{{ showDraft ? "visibility_off" : "visibility" }}</span>
              </button>
            </div>
            <Button size="sm" :disabled="!draftKey.trim()" @click="useCustom">Use key</Button>
          </div>
        </div>
      </div>
    </Modal>
  </div>
</template>
