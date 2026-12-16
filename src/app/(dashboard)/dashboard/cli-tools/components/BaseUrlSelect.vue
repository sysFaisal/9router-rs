<!-- ponytail: port 1:1 dari 9router cli-tools/components/BaseUrlSelect.js. UPDATER_CONFIG.appPort asal dari shared/constants/config.js (20228) — inline setara Sidebar.vue. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import { readPresets, deletePreset, subscribePresets, stripSlash } from "./cliEndpointPresets.vue";

const ensureV1 = (url) => {
  const trimmed = (url || "").replace(/\/+$/, "");
  if (!trimmed) return "";
  return /\/v1$/.test(trimmed) ? trimmed : `${trimmed}/v1`;
};

const normalizeUrl = (url, withV1) => (withV1 ? ensureV1(url) : stripSlash(url));

const buildOptions = ({ requiresExternalUrl, tunnelEnabled, tunnelPublicUrl, tailscaleEnabled, tailscaleUrl, cloudEnabled, cloudUrl, savedPresets, withV1 }) => {
  const opts = [];
  const wrap = (url) => normalizeUrl(url, withV1);
  if (!requiresExternalUrl) {
    const localUrl = wrap(`http://127.0.0.1:20228`);
    opts.push({ value: "local", label: localUrl, url: localUrl });
  }
  if (tunnelEnabled && tunnelPublicUrl) {
    const u = wrap(tunnelPublicUrl);
    opts.push({ value: "tunnel", label: u, url: u });
  }
  if (tailscaleEnabled && tailscaleUrl) {
    const u = wrap(tailscaleUrl);
    opts.push({ value: "tailscale", label: u, url: u });
  }
  if (cloudEnabled && cloudUrl) {
    const u = wrap(cloudUrl);
    opts.push({ value: "cloud", label: u, url: u });
  }
  savedPresets.forEach((preset) => {
    opts.push({ value: `saved:${preset.name}`, label: preset.baseUrl, url: preset.baseUrl, saved: true, name: preset.name });
  });
  return opts;
};

const props = defineProps({
  modelValue: { type: String, default: undefined },
  value: { type: String, default: "" },
  requiresExternalUrl: { type: Boolean, default: false },
  tunnelEnabled: { type: Boolean, default: false },
  tunnelPublicUrl: { type: String, default: "" },
  tailscaleEnabled: { type: Boolean, default: false },
  tailscaleUrl: { type: String, default: "" },
  cloudEnabled: { type: Boolean, default: false },
  cloudUrl: { type: String, default: "" },
  withV1: { type: Boolean, default: true },
  currentUrl: { type: String, default: "" },
});

const emit = defineEmits(["update:modelValue", "update:value", "change"]);

const currentValue = computed(() => (props.modelValue !== undefined ? props.modelValue : props.value));

function onChange(url) {
  emit("update:modelValue", url);
  emit("update:value", url);
  emit("change", url);
}

const savedPresets = ref([]);
const pickerOpen = ref(false);
const draftUrl = ref("");
const appliedCurrentUrl = ref("");
let unsubscribe = null;

onMounted(() => {
  const sync = () => { savedPresets.value = readPresets(); };
  sync();
  unsubscribe = subscribePresets(sync);
});

onBeforeUnmount(() => { unsubscribe?.(); });

watch(pickerOpen, (open) => { if (open) draftUrl.value = ""; });

const options = computed(() =>
  buildOptions({
    requiresExternalUrl: props.requiresExternalUrl,
    tunnelEnabled: props.tunnelEnabled,
    tunnelPublicUrl: props.tunnelPublicUrl,
    tailscaleEnabled: props.tailscaleEnabled,
    tailscaleUrl: props.tailscaleUrl,
    cloudEnabled: props.cloudEnabled,
    cloudUrl: props.cloudUrl,
    savedPresets: savedPresets.value,
    withV1: props.withV1,
  }),
);

// Adopt the configured URL only when it changes; never overwrite a manual choice.
watch(
  () => [props.currentUrl, options.value, currentValue.value],
  () => {
    if (!props.currentUrl) return;
    const desired = normalizeUrl(props.currentUrl, props.withV1);
    if (!desired || appliedCurrentUrl.value === desired) return;
    appliedCurrentUrl.value = desired;
    if (normalizeUrl(currentValue.value, props.withV1) === desired) return;
    const match = options.value.find((option) => normalizeUrl(option.url, props.withV1) === desired);
    onChange(match ? match.url : desired);
  },
);

// First visit: start from the first available endpoint.
watch(
  () => [currentValue.value, props.currentUrl, options.value],
  () => {
    if (currentValue.value || props.currentUrl || !options.value.length) return;
    onChange(options.value[0].url);
  },
);

const selected = computed(() => options.value.find((option) => normalizeUrl(option.url, props.withV1) === normalizeUrl(currentValue.value, props.withV1)));
const displayValue = computed(() => selected.value?.label || currentValue.value || "Select endpoint");

function choose(url) {
  onChange(url);
  pickerOpen.value = false;
}

function useCustom() {
  const url = normalizeUrl(draftUrl.value.trim(), props.withV1);
  if (url) choose(url);
}

function removeSaved(name, url) {
  deletePreset(name);
  if (normalizeUrl(currentValue.value, props.withV1) === normalizeUrl(url, props.withV1)) onChange("");
}
</script>

<template>
  <div class="min-w-0">
    <button
      type="button"
      @click="pickerOpen = true"
      aria-haspopup="dialog"
      :aria-expanded="pickerOpen"
      :aria-label="`Endpoint: ${displayValue}`"
      class="flex h-9 w-full min-w-0 items-center justify-between gap-2 rounded-full px-3 text-left text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
    >
      <span :class="`min-w-0 truncate font-mono ${currentValue ? '' : 'text-text-muted'}`">{{ displayValue }}</span>
      <span class="material-symbols-outlined shrink-0 text-text-muted" style="font-size: 14px">expand_more</span>
    </button>

    <Modal :is-open="pickerOpen" title="Select Endpoint" size="md" @close="pickerOpen = false">
      <div class="flex flex-col gap-1.5">
        <div v-for="option in options" :key="option.value" class="flex items-center gap-1">
          <button
            type="button"
            @click="choose(option.url)"
            :aria-pressed="selected?.value === option.value"
            :class="`flex min-w-0 flex-1 items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-xs transition-colors ${selected?.value === option.value ? 'bg-primary/10 text-primary' : 'text-text-main hover:bg-surface-2'}`"
          >
            <span class="min-w-0 truncate font-mono">{{ option.label }}</span>
            <span v-if="selected?.value === option.value" class="material-symbols-outlined text-[16px]">check</span>
          </button>
          <button
            v-if="option.saved"
            type="button"
            @click="removeSaved(option.name, option.url)"
            title="Delete saved endpoint"
            aria-label="Delete saved endpoint"
            class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-red-500/10 hover:text-red-500"
          >
            <span class="material-symbols-outlined" style="font-size: 16px">delete</span>
          </button>
        </div>

        <p v-if="options.length === 0" class="px-1 py-1 text-xs text-text-muted">No endpoints available — enter one below.</p>

        <div class="mt-2 rounded-2xl border border-border bg-surface-2/50 p-3">
          <p class="text-xs font-medium text-text-main">Use a custom endpoint</p>
          <p id="custom-endpoint-help" class="mt-0.5 text-xs text-text-muted">
            {{ withV1 ? "Use a URL ending in /v1." : "Use the full base URL." }}
          </p>
          <div class="mt-2 flex items-center gap-2">
            <input
              v-model="draftUrl"
              type="url"
              :placeholder="withV1 ? 'https://example.com/v1' : 'https://example.com'"
              aria-label="Custom endpoint"
              aria-describedby="custom-endpoint-help"
              autocomplete="off"
              spellcheck="false"
              class="h-9 min-w-0 flex-1 rounded-full px-3 font-mono text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
              @keydown.enter="useCustom"
            />
            <Button size="sm" :disabled="!draftUrl.trim()" @click="useCustom">Use</Button>
          </div>
        </div>
      </div>
    </Modal>
  </div>
</template>
