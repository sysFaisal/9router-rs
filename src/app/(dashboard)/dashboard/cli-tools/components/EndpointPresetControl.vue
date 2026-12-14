<!-- ponytail: port 1:1 dari 9router cli-tools/components/EndpointPresetControl.js. Penyimpanan preset murni localStorage browser (sama seperti asal). -->
<script setup>
import { computed, onMounted, ref } from "vue";

const STORAGE_KEY = "9router.cliToolEndpointPresets";

function maskApiKey(apiKey) {
  if (!apiKey) return "No API key";
  if (apiKey.length <= 12) return `${apiKey.slice(0, 4)}...`;
  return `${apiKey.slice(0, 8)}...${apiKey.slice(-4)}`;
}

function normalizePresets(value) {
  if (!Array.isArray(value)) return [];
  return value.filter((preset) => preset?.name && preset?.baseUrl && preset?.apiKey);
}

function readLocalPresets() {
  if (typeof window === "undefined") return [];
  try {
    return normalizePresets(JSON.parse(window.localStorage.getItem(STORAGE_KEY) || "[]"));
  } catch {
    return [];
  }
}

function writePresets(presets) {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(STORAGE_KEY, JSON.stringify(normalizePresets(presets)));
}

const props = defineProps({
  baseUrl: { type: String, default: "" },
  apiKey: { type: String, default: "" },
});

const emit = defineEmits(["update:baseUrl", "update:apiKey"]);

const presets = ref([]);
const selectedName = ref("");

onMounted(() => {
  presets.value = readLocalPresets();
});

const selectedPreset = computed(() => presets.value.find((preset) => preset.name === selectedName.value) || null);

function handleSelect(name) {
  selectedName.value = name;
  const preset = presets.value.find((item) => item.name === name);
  if (!preset) return;
  emit("update:baseUrl", preset.baseUrl);
  emit("update:apiKey", preset.apiKey);
}

function handleSave() {
  const trimmedBaseUrl = (props.baseUrl || "").trim();
  const trimmedApiKey = (props.apiKey || "").trim();
  if (!trimmedBaseUrl || !trimmedApiKey) return;

  let defaultName = selectedPreset.value?.name || trimmedBaseUrl;
  try {
    defaultName = selectedPreset.value?.name || new URL(trimmedBaseUrl).host;
  } catch {
    defaultName = selectedPreset.value?.name || trimmedBaseUrl;
  }
  const name = window.prompt("Preset name", defaultName);
  if (!name?.trim()) return;

  const nextPreset = { name: name.trim(), baseUrl: trimmedBaseUrl, apiKey: trimmedApiKey };
  const nextPresets = [
    ...presets.value.filter((preset) => preset.name !== nextPreset.name),
    nextPreset,
  ].sort((a, b) => a.name.localeCompare(b.name));

  presets.value = nextPresets;
  selectedName.value = nextPreset.name;
  writePresets(nextPresets);
}

function handleDelete() {
  if (!selectedPreset.value) return;
  const nextPresets = presets.value.filter((preset) => preset.name !== selectedPreset.value.name);
  presets.value = nextPresets;
  selectedName.value = "";
  writePresets(nextPresets);
}
</script>

<template>
  <div class="flex items-center gap-2">
    <span class="w-32 shrink-0 text-sm font-semibold text-text-main text-right">Preset</span>
    <span class="material-symbols-outlined text-text-muted text-[14px]">arrow_forward</span>
    <select
      :value="selectedName"
      class="h-9 min-w-0 flex-1 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
      @change="handleSelect($event.target.value)"
    >
      <option value="">Manual / current endpoint</option>
      <option v-for="preset in presets" :key="preset.name" :value="preset.name">
        {{ preset.name }} - {{ preset.baseUrl }} ({{ maskApiKey(preset.apiKey) }})
      </option>
    </select>
    <button
      type="button"
      :disabled="!baseUrl || !apiKey"
      class="h-9 rounded-full px-3 border text-xs lg-inset text-text-main hover:border-brand-500 disabled:opacity-50 disabled:cursor-not-allowed shrink-0"
      title="Save current Base URL and API key as a browser-local preset"
      @click="handleSave"
    >
      Save
    </button>
    <button
      v-if="selectedPreset"
      type="button"
      class="p-1 text-text-muted hover:text-red-500 rounded transition-colors"
      title="Delete selected preset"
      @click="handleDelete"
    >
      <span class="material-symbols-outlined text-[14px]">delete</span>
    </button>
  </div>
</template>
