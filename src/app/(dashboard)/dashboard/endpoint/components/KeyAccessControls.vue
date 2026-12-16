<!-- ponytail: port 1:1 dari 9router endpoint/components/KeyAccessControls.js. Save access nyata via PUT /api/keys/{id} di parent. Picker memakai ModelSelectModal shared yang sama dengan halaman Combo & Vision Adapter (grouping provider, caps, custom/live model, wildcard provider/*), sehingga model yang terlihat di Combo juga terlihat di sini. -->
<script setup>
import { computed, ref } from "vue";
import Toggle from "@/shared/components/Toggle.vue";
import ModelSelectModal from "@/shared/components/ModelSelectModal.vue";

// Katalog picker diisi parent (sama dengan combos/page.vue).
const props = defineProps({
  apiKey: { type: Object, required: true },
  inline: { type: Boolean, default: false },
  activeProviders: { type: Array, default: () => [] },
  modelAliases: { type: Object, default: () => ({}) },
  providerNodes: { type: Array, default: () => [] },
  customModels: { type: Array, default: () => [] },
  disabledModels: { type: Object, default: () => ({}) },
  liveModels: { type: Object, default: () => ({}) },
  modelCaps: { type: Object, default: () => ({}) },
  combos: { type: Array, default: () => [] },
});

const emit = defineEmits(["change", "request-restrict"]);

const pickerOpen = ref(false);

const access = computed(() => props.apiKey.access || { restricted: false, allow: [] });

function setAllow(allow) {
  emit("change", { restricted: true, allow });
}

function add(entry) {
  const value = entry?.value;
  if (value && !access.value.allow.some((e) => e.toLowerCase() === value.toLowerCase())) {
    setAllow([...access.value.allow, value]);
  }
}

function addBatch(entries) {
  if (!Array.isArray(entries) || entries.length === 0) return;
  const next = [...access.value.allow];
  const seen = new Set(next.map((e) => e.toLowerCase()));
  for (const entry of entries) {
    const value = entry?.value || (typeof entry === "string" ? entry : "");
    if (value && !seen.has(value.toLowerCase())) {
      seen.add(value.toLowerCase());
      next.push(value);
    }
  }
  if (next.length !== access.value.allow.length) {
    setAllow(next);
  }
}

function remove(value) {
  const found = access.value.allow.find((e) => e.toLowerCase() === String(value).toLowerCase());
  if (found) setAllow(access.value.allow.filter((e) => e !== found));
}

function removeBatch(entries) {
  if (!Array.isArray(entries) || entries.length === 0) return;
  const targets = new Set(
    entries
      .map((entry) => entry?.value || (typeof entry === "string" ? entry : ""))
      .filter(Boolean)
      .map((v) => v.toLowerCase()),
  );
  if (targets.size === 0) return;
  const next = access.value.allow.filter((e) => !targets.has(String(e).toLowerCase()));
  if (next.length !== access.value.allow.length) {
    setAllow(next);
  }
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

    <!-- Picker sama dengan halaman Combo & Vision Adapter: grouping per provider
         (icon, caps, custom/live model, wildcard provider/*), pencarian katalog
         penuh termasuk regex & negasi. -->
    <ModelSelectModal
      :is-open="pickerOpen"
      :title="`Allowed for &quot;${apiKey.name || ''}&quot;`"
      size="lg"
      :close-on-select="false"
      allow-provider-wildcard
      :active-providers="activeProviders"
      :model-aliases="modelAliases"
      :provider-nodes="providerNodes"
      :custom-models="customModels"
      :disabled-models="disabledModels"
      :live-models="liveModels"
      :model-caps="modelCaps"
      :combos="combos"
      :added-model-values="access.allow"
      @select="add"
      @deselect="(model) => remove(model?.value || model)"
      @select-batch="addBatch"
      @deselect-batch="removeBatch"
      @close="pickerOpen = false"
    />
  </div>
</template>
