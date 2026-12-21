<!-- ponytail: port 1:1 dari 9router endpoint/components/KeyLimitFields.js. Select/SegmentedControl shared dipakai langsung. Konstanta apiKeys + formatLimitAmount diduplikasi lokal. -->
<script setup>
import { computed, ref } from "vue";
import Input from "@/shared/components/Input.vue";
import Select from "@/shared/components/Select.vue";
import SegmentedControl from "@/shared/components/SegmentedControl.vue";
import Button from "@/shared/components/Button.vue";
import ModelSelectModal from "@/shared/components/ModelSelectModal.vue";
import { cn } from "@/shared/utils/cn.js";

const KEY_LIMIT_RESETS = [
  { value: "never", label: "Never", per: "in total" },
  { value: "daily", label: "Daily", per: "per day" },
  { value: "weekly", label: "Weekly", per: "per week" },
  { value: "monthly", label: "Monthly", per: "per month" },
];
const KEY_LIMIT_DEFAULT_RESET = "monthly";
const KEY_LIMIT_MAX = { usd: 1000000, tokens: 1000000000000 };
const KEY_EXPIRY_PRESETS = [
  { value: "never", label: "Never", days: null },
  { value: "7d", label: "7 days", days: 7 },
  { value: "30d", label: "30 days", days: 30 },
  { value: "90d", label: "90 days", days: 90 },
  { value: "custom", label: "Custom date", days: null },
];

function formatLimitAmount(type, n, { unit = true } = {}) {
  const value = Number(n) || 0;
  if (type === "tokens") {
    const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(value);
    return unit ? `${compact} tokens` : compact;
  }
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(value);
}

// Tampilkan angka di input dengan pemisah ribuan titik (1000 → "1.000"),
// desimal pakai koma (1500.5 → "1.500,5"). Nilai mentah tetap disimpan tanpa pemisah.
function formatAmountInput(value) {
  const raw = String(value ?? "");
  if (!raw) return "";
  const [intPart, decPart] = raw.split(".");
  // Only group the leading integer when actually there is an integer part;
  // an empty leading part (input like ".5") stays untouched.
  const grouped = raw.startsWith(".") ? intPart : (intPart || "0").replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  return decPart !== undefined ? `${grouped},${decPart}` : grouped;
}

// Kebalikan formatAmountInput. Menerima format Indonesia (1.000.000,5) dan
// US (1,000,000.5). Aturan tebak: bila dua jenis separator muncul, separator
// terakhir = desimal. Sebaliknya: separator yang tepat didiikuti 3 digit =
// ribuan (mis. "3.000" = 3000, walau ketik "3000" lalu sisip "0"), selain itu
// = desimal (mis. "1.5" = 1,5).
function parseAmountInput(input) {
  let raw = String(input ?? "").replace(/[^\d.,-]/g, "");
  const negative = raw.startsWith("-");
  raw = raw.replace(/-/g, "");
  if (!raw) return "";
  const lastDot = raw.lastIndexOf(".");
  const lastComma = raw.lastIndexOf(",");
  let decimalSep = "";
  if (lastDot !== -1 && lastComma !== -1) {
    decimalSep = lastDot > lastComma ? "." : ",";
  } else if (lastComma !== -1) {
    decimalSep = ",";
  } else if (lastDot !== -1) {
    const parts = raw.split(".");
    const three = (p) => p.length === 3;
    // Field terkendali: ketik "0" di field yang menampilkan "3.000" menghasilkan
    // "3.0000" — grup terakhir jadi 4 digit. Itu ribuan yang sedang diketik,
    // bukan desimal. Grup pertama 1–3 digit (hasil formatAmountInput), grup
    // tengah tepat 3 digit, grup terakhir 3–4 digit => ribuan. Selain itu
    // (mis. "3.5", "10.25") titik = desimal.
    const thousands =
      parts.length > 1 &&
      parts[0].length >= 1 && parts[0].length <= 3 &&
      parts.slice(1, -1).every(three) &&
      (three(parts[parts.length - 1]) || parts[parts.length - 1].length === 4);
    decimalSep = thousands ? "" : ".";
  }
  let intPart;
  let decPart = "";
  if (decimalSep) {
    const idx = raw.lastIndexOf(decimalSep);
    intPart = raw.slice(0, idx).replace(/[.,]/g, "");
    decPart = raw.slice(idx + 1).replace(/[.,]/g, "");
  } else {
    intPart = raw.replace(/[.,]/g, "");
  }
  intPart = intPart.replace(/^0+(?=\d)/, "") || "";
  // Pertahankan separator desimal di ujung ("3," -> "3.") agar ketikan USD
  // "3,5" tidak berubah jadi "35" saat field terformat ulang.
  const trailingSep = decimalSep && raw.endsWith(decimalSep);
  const value = decPart ? `${intPart}.${decPart}` : trailingSep ? `${intPart}.` : intPart;
  return negative && value !== "" && value !== "." ? `-${value}` : value;
}

const NO_LIMIT = "none";
const MODE_OPTIONS = [
  { value: NO_LIMIT, label: "No limit" },
  { value: "usd", label: "USD" },
  { value: "tokens", label: "Tokens" },
];
const RESET_OPTIONS = KEY_LIMIT_RESETS.map(({ value, label }) => ({ value, label }));
const EXPIRY_OPTIONS = KEY_EXPIRY_PRESETS.map(({ value, label }) => ({ value, label }));

const pad = (n) => String(n).padStart(2, "0");
const toDateInput = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const fmtDate = (d) => d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });

function expiryDate(form) {
  const preset = KEY_EXPIRY_PRESETS.find((p) => p.value === form.expiry);
  if (preset?.days) return new Date(Date.now() + preset.days * 86400000);
  if (form.expiry !== "custom" || !form.customDate) return null;
  const original = form.originalExpiresAt ? new Date(form.originalExpiresAt) : null;
  if (original && toDateInput(original) === form.customDate) return original;
  const [y, m, d] = form.customDate.split("-").map(Number);
  return new Date(y, m - 1, d, 23, 59, 59, 999);
}

function summary(form) {
  const parts = [];
  if (form.mode !== NO_LIMIT && Number(form.amount) > 0) {
    const amount = formatLimitAmount(form.mode, Number(form.amount));
    const per = KEY_LIMIT_RESETS.find((r) => r.value === form.reset)?.per || "";
    parts.push(`Requests are blocked once this key uses ${amount} ${per}.`);
  } else {
    parts.push("No usage limit.");
  }
  const expires = expiryDate(form);
  parts.push(expires ? `Stops working after ${fmtDate(expires)}.` : "Never expires.");
  return parts.join(" ");
}

const props = defineProps({
  value: { type: Object, required: true },
  idPrefix: { type: String, required: true },
});

const emit = defineEmits(["change"]);

const hasLimit = computed(() => props.value.mode !== NO_LIMIT);
const summaryText = computed(() => summary(props.value));
const todayInput = computed(() => toDateInput(new Date()));

function set(patch) {
  emit("change", { ...props.value, ...patch });
}

function onModeChange(mode) {
  set({ mode, amount: mode === props.value.mode ? props.value.amount : "" });
}

const MODEL_MODE_OPTIONS = [
  { value: "usd", label: "USD" },
  { value: "tokens", label: "Tokens" },
];
const modelLimits = computed(() => props.value.modelLimits || []);
const showModelSelect = ref(false);
const pickerIndex = ref(-1);
const usedModelValues = computed(() => modelLimits.value.map((entry) => entry.model).filter(Boolean));

function openModelPicker(index) {
  pickerIndex.value = index;
  showModelSelect.value = true;
}

function onModelPicked(model) {
  const value = model?.value;
  if (value && pickerIndex.value >= 0) setModelLimit(pickerIndex.value, { model: value });
}
const modelLimitCountLabel = computed(() =>
  modelLimits.value.length === 0
    ? "No per-model limits. Any usage limit above applies to every model."
    : `${modelLimits.value.length} model-specific limit${modelLimits.value.length === 1 ? "" : "s"} configured.`,
);

function setModelLimit(index, patch) {
  const next = modelLimits.value.map((entry, i) => (i === index ? { ...entry, ...patch } : entry));
  set({ modelLimits: next });
}

function addModelLimit() {
  set({
    modelLimits: [
      ...modelLimits.value,
      { model: "", mode: "usd", amount: "", reset: KEY_LIMIT_DEFAULT_RESET },
    ],
  });
}

function removeModelLimit(index) {
  set({ modelLimits: modelLimits.value.filter((_, i) => i !== index) });
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex flex-col gap-1.5">
      <span class="text-sm font-medium text-text-main">Usage limit</span>
      <SegmentedControl size="sm" aria-label="Usage limit type" :options="MODE_OPTIONS" :value="value.mode" class-name="self-start" @change="onModeChange" />
    </div>

    <div v-if="hasLimit" class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      <Input
        :id="`${idPrefix}-limit-amount`"
        :label="value.mode === 'usd' ? 'Amount (USD)' : 'Amount (tokens)'"
        type="text"
        :input-mode="value.mode === 'usd' ? 'decimal' : 'numeric'"
        :icon="value.mode === 'usd' ? 'attach_money' : 'data_usage'"
        :placeholder="value.mode === 'usd' ? '10,00' : '1.000.000'"
        hint="Leave empty for no usage limit (per-model limits still apply)."
        :model-value="formatAmountInput(value.amount)"
        @input="set({ amount: parseAmountInput($event.target.value) })"
      />
      <Select :id="`${idPrefix}-limit-reset`" label="Resets" :options="RESET_OPTIONS" :value="value.reset" @change="(v) => set({ reset: v })" />
    </div>

    <div class="flex flex-col gap-2 border-t border-black/5 pt-4 dark:border-white/10">
      <div class="flex items-start justify-between gap-2">
        <div>
          <span class="text-sm font-medium text-text-main">Per-model limits</span>
          <p class="text-xs text-text-muted">Cap a specific model per day, week, month or in total.</p>
        </div>
        <Button size="sm" variant="secondary" icon="add" @click="addModelLimit">Add</Button>
      </div>
      <p v-if="modelLimits.length === 0" class="text-xs text-text-muted">{{ modelLimitCountLabel }}</p>
      <div v-for="(entry, index) in modelLimits" :key="index" class="flex flex-col gap-3 rounded-lg border border-black/5 p-3 dark:border-white/10">
        <div class="flex items-end gap-2">
          <div class="flex min-w-0 flex-1 flex-col gap-1.5">
            <span class="text-sm font-medium text-text-main">Model</span>
            <button
              type="button"
              :id="`${idPrefix}-model-${index}`"
              :class="cn(
                'flex w-full min-w-0 items-center justify-between gap-2 py-2.5 px-3.5 text-left text-sm text-text-main',
                'lg-inset rounded-[14px] appearance-none',
                'transition-all duration-200 lg-interactive hover:border-brand-500/40',
                !entry.model && 'text-text-muted',
              )"
              @click="openModelPicker(index)"
            >
              <span class="truncate">{{ entry.model || "Select model" }}</span>
              <span class="material-symbols-outlined shrink-0 text-[18px] text-text-muted">expand_more</span>
            </button>
          </div>
          <Select
            :id="`${idPrefix}-model-type-${index}`"
            class-name="w-28 shrink-0"
            label="Type"
            :options="MODEL_MODE_OPTIONS"
            :value="entry.mode"
            @change="(v) => setModelLimit(index, { mode: v, amount: v === entry.mode ? entry.amount : '' })"
          />
        </div>
        <Input
          :id="`${idPrefix}-model-amount-${index}`"
          label="Amount"
          type="text"
          :input-mode="entry.mode === 'usd' ? 'decimal' : 'numeric'"
          :placeholder="entry.mode === 'usd' ? '10,00' : '1.000.000'"
          :model-value="formatAmountInput(entry.amount)"
          @input="setModelLimit(index, { amount: parseAmountInput($event.target.value) })"
        />
        <div class="flex items-end gap-2">
          <Select
            :id="`${idPrefix}-model-reset-${index}`"
            class-name="w-40 shrink-0"
            label="Resets"
            :options="RESET_OPTIONS"
            :value="entry.reset"
            @change="(v) => setModelLimit(index, { reset: v })"
          />
          <button
            type="button"
            aria-label="Remove model limit"
            class="ml-auto flex size-9 shrink-0 items-center justify-center rounded-full text-red-500 transition-colors hover:bg-red-500/10"
            @click="removeModelLimit(index)"
          >
            <span class="material-symbols-outlined text-[18px]">delete</span>
          </button>
        </div>
      </div>
    </div>

    <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      <Select :id="`${idPrefix}-expiry`" label="Expires" :options="EXPIRY_OPTIONS" :value="value.expiry" @change="(v) => set({ expiry: v })" />
      <Input
        v-if="value.expiry === 'custom'"
        :id="`${idPrefix}-expiry-date`"
        label="Expiry date"
        type="date"
        :min="todayInput"
        :model-value="value.customDate"
        @input="set({ customDate: $event.target.value })"
      />
    </div>

    <p class="text-xs text-text-muted">{{ summaryText }}</p>

    <ModelSelectModal
      :is-open="showModelSelect"
      title="Select Model for Limit"
      :added-model-values="usedModelValues"
      @select="onModelPicked"
      @deselect="onModelPicked"
      @close="showModelSelect = false"
      @update:is-open="showModelSelect = $event"
    />
  </div>
</template>

<script>
const NO_LIMIT = "none";
const KEY_LIMIT_DEFAULT_RESET = "monthly";
const KEY_LIMIT_MAX = { usd: 1000000, tokens: 1000000000000 };
const KEY_EXPIRY_PRESETS = [
  { value: "never", label: "Never", days: null },
  { value: "7d", label: "7 days", days: 7 },
  { value: "30d", label: "30 days", days: 30 },
  { value: "90d", label: "90 days", days: 90 },
  { value: "custom", label: "Custom date", days: null },
];

const pad = (n) => String(n).padStart(2, "0");
const toDateInput = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

export function formatLimitAmount(type, n, { unit = true } = {}) {
  const value = Number(n) || 0;
  if (type === "tokens") {
    const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(value);
    return unit ? `${compact} tokens` : compact;
  }
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(value);
}

export function limitFormFromKey(key) {
  const expires = key?.expiresAt ? new Date(key.expiresAt) : null;
  return {
    mode: key?.limit?.type || NO_LIMIT,
    amount: key?.limit ? String(key.limit.value) : "",
    reset: key?.limit?.reset || KEY_LIMIT_DEFAULT_RESET,
    modelLimits: (key?.modelLimits || []).map((entry) => ({
      model: entry.model || "",
      mode: entry.type || "usd",
      amount: entry.value != null ? String(entry.value) : "",
      reset: entry.reset || KEY_LIMIT_DEFAULT_RESET,
    })),
    expiry: expires ? "custom" : "never",
    customDate: expires ? toDateInput(expires) : "",
    originalExpiresAt: key?.expiresAt || null,
  };
}

function expiryDate(form) {
  const preset = KEY_EXPIRY_PRESETS.find((p) => p.value === form.expiry);
  if (preset?.days) return new Date(Date.now() + preset.days * 86400000);
  if (form.expiry !== "custom" || !form.customDate) return null;
  const original = form.originalExpiresAt ? new Date(form.originalExpiresAt) : null;
  if (original && toDateInput(original) === form.customDate) return original;
  const [y, m, d] = form.customDate.split("-").map(Number);
  return new Date(y, m - 1, d, 23, 59, 59, 999);
}

// Limit global hanya berlaku bila mode != none dan amount > 0.
// Amount kosong/0 = tanpa limit global (per-model limit boleh berdiri sendiri).
function globalLimitValue(form) {
  if (form.mode === NO_LIMIT) return null;
  const n = Number(form.amount);
  if (form.amount === "" || !Number.isFinite(n) || n <= 0) return null;
  return n;
}

export function limitFormError(form) {
  if (form.mode !== NO_LIMIT) {
    const n = Number(form.amount);
    if (form.amount !== "" && Number.isFinite(n) && n > 0) {
      if (form.mode === "tokens" && !Number.isInteger(n)) return "Token limit must be a whole number.";
      if (n > KEY_LIMIT_MAX[form.mode]) return `Limit must be at most ${formatLimitAmount(form.mode, KEY_LIMIT_MAX[form.mode])}.`;
    }
  }
  const seen = new Set();
  for (const entry of form.modelLimits || []) {
    const model = (entry.model || "").trim();
    if (!model) return "Enter a model for each per-model limit.";
    const key = model.toLowerCase();
    if (seen.has(key)) return `Duplicate model limit for "${model}".`;
    seen.add(key);
    const n = Number(entry.amount);
    if (entry.amount === "" || !Number.isFinite(n) || n <= 0) return `Enter a limit greater than 0 for ${model}.`;
    if (entry.mode === "tokens" && !Number.isInteger(n)) return `Token limit for ${model} must be a whole number.`;
    if (n > KEY_LIMIT_MAX[entry.mode]) return `Limit for ${model} must be at most ${formatLimitAmount(entry.mode, KEY_LIMIT_MAX[entry.mode])}.`;
  }
  if (form.expiry === "custom") {
    if (!form.customDate) return "Pick an expiry date.";
    const isOriginal = form.originalExpiresAt && toDateInput(new Date(form.originalExpiresAt)) === form.customDate;
    if (!isOriginal && expiryDate(form) <= new Date()) return "Expiry date must be in the future.";
  }
  return null;
}

export function limitPayloadFromForm(form) {
  const expires = expiryDate(form);
  const limitValue = globalLimitValue(form);
  return {
    limit: limitValue === null ? null : { type: form.mode, value: limitValue, reset: form.reset },
    modelLimits: (form.modelLimits || []).map((entry) => ({
      model: entry.model.trim(),
      type: entry.mode,
      value: Number(entry.amount),
      reset: entry.reset,
    })),
    expiresAt: expires ? expires.toISOString() : null,
  };
}
</script>
