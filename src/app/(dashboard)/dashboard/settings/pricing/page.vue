<!-- ponytail: port 1:1 dari 9router settings/pricing/page.js. PricingModal shared belum terport Vue -> modal tabel lokal setara di file ini. Data pricing dari GET /api/pricing nyata dengan fallback preview lokal; Save=PATCH /api/pricing, Reset=DELETE /api/pricing (route nyata di src/proxy.rs; POST /api/pricing/reset-all tidak terdaftar di router, jadi tidak dipakai). -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";

// ponytail: fallback persis bila GET /api/pricing gagal atau bukan object.
const previewPricing = {
  ce: {
    "deepseek-v4-flash": { input: 0.14, output: 0.28, cached: 0.014, reasoning: 0.28, cache_creation: 0.175 },
    "qwen3-coder": { input: 0.5, output: 2.0, cached: 0.05, reasoning: 2.0, cache_creation: 0.625 },
  },
  openai: {
    "gpt-5": { input: 1.25, output: 10.0, cached: 0.125, reasoning: 10.0, cache_creation: 1.5625 },
  },
  anthropic: {
    "claude-sonnet-4-5": { input: 3.0, output: 15.0, cached: 0.3, reasoning: 15.0, cache_creation: 3.75 },
  },
  gemini: {
    "gemini-2.5-pro": { input: 1.25, output: 10.0, cached: 0.315, reasoning: 10.0, cache_creation: 1.5625 },
  },
  xai: {
    "grok-4": { input: 3.0, output: 15.0, cached: 0.75, reasoning: 15.0, cache_creation: 3.75 },
  },
  openrouter: {
    "auto": { input: 1.0, output: 3.0, cached: 0.1, reasoning: 3.0, cache_creation: 1.25 },
  },
};

const loading = ref(false);
const showModal = ref(false);
const currentPricing = ref(previewPricing);
const pricingFields = ["input", "output", "cached", "reasoning", "cache_creation"];
const editingPricing = ref(JSON.parse(JSON.stringify(previewPricing)));

const modelCount = computed(() => {
  if (!currentPricing.value) return 0;
  let count = 0;
  for (const provider in currentPricing.value) {
    count += Object.keys(currentPricing.value[provider]).length;
  }
  return count;
});

const providers = computed(() => {
  if (!currentPricing.value) return [];
  return Object.keys(currentPricing.value).sort();
});

const previewProviders = computed(() => Object.keys(currentPricing.value || {}).slice(0, 5));
const extraProviderCount = computed(() => Object.keys(currentPricing.value || {}).length - 5);
const allProviders = computed(() => Object.keys(editingPricing.value).sort());

function onPricingInput(provider, model, field, raw) {
  const numValue = parseFloat(raw);
  if (Number.isNaN(numValue) || numValue < 0) return;
  if (!editingPricing.value[provider]) editingPricing.value[provider] = {};
  if (!editingPricing.value[provider][model]) editingPricing.value[provider][model] = {};
  editingPricing.value[provider][model][field] = numValue;
}

const apiError = ref("");
const saving = ref(false);
const resetting = ref(false);

function apiErrorMessage(err, fallbackBody) {
  if (fallbackBody && typeof fallbackBody.error === "string" && fallbackBody.error.trim()) return fallbackBody.error;
  return err?.message || "Permintaan gagal. Silakan coba lagi.";
}

async function loadPricing() {
  try {
    const res = await fetch("/api/pricing", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (data && typeof data === "object" && !Array.isArray(data)) {
      currentPricing.value = data;
      editingPricing.value = JSON.parse(JSON.stringify(data));
    }
  } catch {
    // ponytail: preview lokal tetap tampil.
  }
}
onMounted(loadPricing);

async function handleSavePricing() {
  if (saving.value || resetting.value) return;
  saving.value = true;
  apiError.value = "";
  try {
    const res = await fetch("/api/pricing", {
      method: "PATCH",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(editingPricing.value),
    });
    if (!res.ok) {
      let body = null;
      try { body = await res.json(); } catch { /* abaikan */ }
      apiError.value = apiErrorMessage(null, body);
      return;
    }
    currentPricing.value = JSON.parse(JSON.stringify(editingPricing.value));
    showModal.value = false;
  } catch (err) {
    apiError.value = apiErrorMessage(err, null);
  } finally {
    saving.value = false;
  }
}
async function handleResetPricing() {
  if (saving.value || resetting.value) return;
  resetting.value = true;
  apiError.value = "";
  try {
    const res = await fetch("/api/pricing", { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) {
      let body = null;
      try { body = await res.json(); } catch { /* abaikan */ }
      apiError.value = apiErrorMessage(null, body);
      return;
    }
    await loadPricing();
  } catch (err) {
    apiError.value = apiErrorMessage(err, null);
  } finally {
    resetting.value = false;
  }
}
</script>

<template>
  <div class="max-w-5xl mx-auto space-y-6">
    <div class="flex items-center justify-between gap-4">
      <div>
        <h2 class="text-2xl font-semibold tracking-tight">Pricing Settings</h2>
        <p class="text-text-muted mt-1">Configure pricing rates for cost tracking and calculations</p>
      </div>
      <Button icon="edit" @click="showModal = true">Edit Pricing</Button>
    </div>

    <div class="grid grid-cols-1 md:grid-cols-3 gap-4">
      <Card class-name="p-4">
        <div class="text-text-muted text-sm uppercase font-semibold">Total Models</div>
        <div class="text-2xl font-bold mt-1 tabular-nums">{{ loading ? "..." : modelCount }}</div>
      </Card>
      <Card class-name="p-4">
        <div class="text-text-muted text-sm uppercase font-semibold">Providers</div>
        <div class="text-2xl font-bold mt-1 tabular-nums">{{ loading ? "..." : providers.length }}</div>
      </Card>
      <Card class-name="p-4">
        <div class="text-text-muted text-sm uppercase font-semibold">Status</div>
        <div class="text-2xl font-bold mt-1 text-success">{{ loading ? "..." : "Active" }}</div>
      </Card>
    </div>

    <Card class-name="p-6">
      <h2 class="text-xl font-semibold mb-4">How Pricing Works</h2>
      <div class="space-y-3 text-sm text-text-muted">
        <p>
          <strong>Cost Calculation:</strong> Costs are calculated based on token usage and pricing rates.
          Each request's cost is determined by: (input_tokens × input_rate) + (output_tokens × output_rate) + (cached_tokens × cached_rate)
        </p>
        <p>
          <strong>Pricing Format:</strong> All rates are in <strong>dollars per million tokens</strong> ($/1M tokens).
          Example: An input rate of 2.50 means $2.50 per 1,000,000 input tokens.
        </p>
        <p><strong>Token Types:</strong></p>
        <ul class="list-disc list-inside ml-4 space-y-1">
          <li><strong>Input:</strong> Standard prompt tokens</li>
          <li><strong>Output:</strong> Completion/response tokens</li>
          <li><strong>Cached:</strong> Cached input tokens (typically 50% of input rate)</li>
          <li><strong>Reasoning:</strong> Special reasoning/thinking tokens (fallback to output rate)</li>
          <li><strong>Cache Creation:</strong> Tokens used to create cache entries (fallback to input rate)</li>
        </ul>
        <p>
          <strong>Custom Pricing:</strong> You can override default pricing for specific models.
          Reset to defaults anytime to restore standard rates.
        </p>
      </div>
    </Card>

    <Card class-name="p-6">
      <div class="flex items-center justify-between mb-4">
        <h2 class="text-xl font-semibold">Current Pricing Overview</h2>
        <button type="button" class="text-primary hover:underline text-sm" @click="showModal = true">View Full Details</button>
      </div>
      <div v-if="loading" class="text-center py-4 text-text-muted">Loading pricing data...</div>
      <div v-else-if="currentPricing" class="space-y-3">
        <div v-for="provider in previewProviders" :key="provider" class="text-sm">
          <span class="font-semibold">{{ provider.toUpperCase() }}:</span>
          <span class="text-text-muted"> {{ Object.keys(currentPricing[provider]).length }} models</span>
        </div>
        <div v-if="Object.keys(currentPricing).length > 5" class="text-sm text-text-muted">+ {{ extraProviderCount }} more providers</div>
      </div>
      <div v-else class="text-text-muted">No pricing data available</div>
    </Card>

    <!-- ponytail: PricingModal shared belum terport — modal tabel lokal setara asal PricingModal.js. -->
    <Modal :is-open="showModal" title="Pricing Configuration" size="full" @close="showModal = false">
      <div class="space-y-6">
        <div class="bg-surface-2 border border-border rounded-lg p-3 text-sm">
          <p class="font-medium mb-1">Pricing Rates Format</p>
          <p class="text-text-muted">
            All rates are in <strong>dollars per million tokens</strong> ($/1M tokens).
            Example: Input rate of 2.50 means $2.50 per 1,000,000 input tokens.
          </p>
        </div>

        <div v-for="provider in allProviders" :key="provider" class="border border-border rounded-lg overflow-hidden">
          <div class="bg-surface-2 px-4 py-2 font-semibold text-sm">{{ provider.toUpperCase() }}</div>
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
                <tr v-for="model in Object.keys(editingPricing[provider]).sort()" :key="model" class="hover:bg-surface-2/50">
                  <td class="px-3 py-2 font-medium">{{ model }}</td>
                  <td v-for="field in pricingFields" :key="field" class="px-3 py-2">
                    <input
                      type="number"
                      step="0.01"
                      min="0"
                      :aria-label="`${model} ${field} rate`"
                      :value="editingPricing[provider][model][field] || 0"
                      class="w-20 px-2 py-1 text-right bg-surface border border-border rounded focus:outline-none focus:border-primary"
                      @input="onPricingInput(provider, model, field, $event.target.value)"
                    />
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>

        <div v-if="allProviders.length === 0" class="text-center py-8 text-text-muted">No pricing data available</div>
        <p v-if="apiError" role="alert" class="text-sm text-red-500">{{ apiError }}</p>
      </div>
      <template #footer>
        <button
          type="button"
          class="px-4 py-2 text-sm text-red-700 dark:text-red-400 hover:bg-red-500/10 rounded border border-red-500/20 transition-colors"
          :disabled="saving || resetting"
          @click="handleResetPricing"
        >Reset to Defaults</button>
        <button
          type="button"
          class="px-4 py-2 text-sm text-text-muted hover:text-text-main border border-border rounded transition-colors"
          @click="showModal = false"
        >Cancel</button>
        <button
          type="button"
          class="px-4 py-2 text-sm bg-[#e56a4a] text-white rounded hover:bg-[#c24a2f] transition-colors"
          :disabled="saving || resetting"
          @click="handleSavePricing"
        >{{ saving ? "Saving..." : "Save Changes" }}</button>
      </template>
    </Modal>
  </div>
</template>
