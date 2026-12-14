<!-- ponytail: port 1:1 dari 9router src/shared/components/PricingModal.js. Load/Save/Reset asal memanggil API pricing — di slice statis data hanya dari prop `pricingData`; Save/Reset dibuat disabled/no-op (tidak ada penyimpanan, tidak ada alert palsu). Input angka tetap dirender lokal setara asal dan hanya mengubah state lokal saat diedit. -->
<script setup>
import { computed, reactive, ref, watch } from "vue";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  pricingData: { type: Object, default: () => ({}) },
});

const emit = defineEmits(["close", "save", "update:isOpen", "update:pricingData"]);

const panelRef = ref(null);

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewPricingData = reactive({});

watch(
  () => props.pricingData,
  (value) => {
    for (const key of Object.keys(previewPricingData)) delete previewPricingData[key];
    Object.assign(previewPricingData, value || {});
  },
  { immediate: true, deep: true },
);

const allProviders = computed(() => Object.keys(previewPricingData).sort());
const pricingFields = ["input", "output", "cached", "reasoning", "cache_creation"];

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: edit harga asal mengubah state lokal lalu Save memanggil API — perubahan lokal hanya memperbarui tampilan dalam slice statis, tidak disimpan/dikirim.
function handlePricingChange(provider, model, field, value) {
  const numValue = parseFloat(value);
  if (Number.isNaN(numValue) || numValue < 0) return;
  if (!previewPricingData[provider]) previewPricingData[provider] = {};
  if (!previewPricingData[provider][model]) previewPricingData[provider][model] = {};
  previewPricingData[provider][model][field] = numValue;
  emit("update:pricingData", previewPricingData);
}

useDialogBehavior({
  isOpen: () => props.isOpen,
  onClose,
  panelRef,
});
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
    <div class="absolute inset-0 lg-scrim" aria-hidden="true" @click="onClose" />
    <div
      ref="panelRef"
      role="dialog"
      aria-modal="true"
      aria-label="Pricing Configuration"
      tabindex="-1"
      class="relative lg-glass-strong rounded-[28px] lg-materialize max-w-6xl w-full max-h-[90vh] overflow-hidden flex flex-col"
    >
      <div class="p-4 border-b border-border flex items-center justify-between">
        <h2 class="text-xl font-semibold">Pricing Configuration</h2>
        <button
          type="button"
          aria-label="Close pricing configuration"
          class="p-1.5 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 text-2xl leading-none"
          @click="onClose"
        >
          ×
        </button>
      </div>

      <div class="flex-1 overflow-auto p-4">
        <div class="space-y-6">
          <div class="bg-surface-2 border border-border rounded-lg p-3 text-sm">
            <p class="font-medium mb-1">Pricing Rates Format</p>
            <p class="text-text-muted">
              All rates are in <strong>dollars per million tokens</strong> ($/1M tokens).
              Example: Input rate of 2.50 means $2.50 per 1,000,000 input tokens.
            </p>
          </div>

          <div v-for="provider in allProviders" :key="provider" class="border border-border rounded-lg overflow-hidden">
            <div class="bg-surface-2 px-4 py-2 font-semibold text-sm">
              {{ provider.toUpperCase() }}
            </div>
            <div class="overflow-x-auto">
              <table class="w-full text-sm">
                <thead class="bg-surface-2 text-text-muted uppercase text-xs">
                  <tr>
                    <th class="px-3 py-2 text-left">Model</th>
                    <th class="px-3 py-2 text-right">Input</th>
                    <th class="px-3 py-2 text-right">Output</th>
                    <th class="px-3 py-2 text-right">Cached</th>
                    <th class="px-3 py-2 text-right">Reasoning</th>
                    <th class="px-3 py-2 text-right">Cache Creation</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-border">
                  <tr
                    v-for="model in Object.keys(previewPricingData[provider] || {}).sort()"
                    :key="model"
                    class="hover:bg-surface-2/50"
                  >
                    <td class="px-3 py-2 font-medium">{{ model }}</td>
                    <td v-for="field in pricingFields" :key="field" class="px-3 py-2">
                      <input
                        type="number"
                        step="0.01"
                        min="0"
                        :aria-label="`${model} ${field} rate`"
                        :value="previewPricingData[provider][model][field] || 0"
                        class="w-20 px-2 py-1 text-right bg-surface border border-border rounded focus:outline-none focus:border-primary"
                        @change="handlePricingChange(provider, model, field, $event.target.value)"
                        @input="handlePricingChange(provider, model, field, $event.target.value)"
                      />
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>

          <div v-if="allProviders.length === 0" class="text-center py-8 text-text-muted">
            No pricing data available
          </div>
        </div>
      </div>

      <div class="p-4 border-t border-border flex items-center justify-between gap-2">
        <!-- ponytail: Reset asal menghapus pricing via API — static preview -> disabled no-op. -->
        <button
          type="button"
          disabled
          class="px-4 py-2 text-sm text-red-700 dark:text-red-400 hover:bg-red-500/10 rounded border border-red-500/20 transition-colors disabled:opacity-50"
        >
          Reset to Defaults
        </button>
        <div class="flex gap-2">
          <button
            type="button"
            class="px-4 py-2 text-sm text-text-muted hover:text-text-main border border-border rounded transition-colors"
            @click="onClose"
          >
            Cancel
          </button>
          <!-- ponytail: Save asal menyimpan pricing via API — static preview -> disabled no-op. -->
          <button
            type="button"
            disabled
            class="px-4 py-2 text-sm bg-[#e56a4a] text-white rounded hover:bg-[#c24a2f] transition-colors disabled:opacity-50"
          >
            Save Changes
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
