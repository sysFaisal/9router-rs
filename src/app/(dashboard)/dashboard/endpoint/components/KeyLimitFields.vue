<!-- ponytail: port 1:1 dari 9router endpoint/components/KeyLimitFields.js. Shared Select/SegmentedControl belum terport Vue -> render lokal setara di file ini (Select = <select> gaya shared, SegmentedControl = grup tombol gaya shared). Konstanta apiKeys + formatLimitAmount diduplikasi lokal. -->
<script setup>
import { computed } from "vue";
import Input from "@/shared/components/Input.vue";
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
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex flex-col gap-1.5">
      <span class="text-sm font-medium text-text-main">Usage limit</span>
      <!-- ponytail: SegmentedControl shared belum terport — struktur tombol lokal setara. -->
      <div role="group" aria-label="Usage limit type" :class="cn('inline-flex items-center p-1 rounded-full overflow-x-auto lg-inset self-start')">
        <button
          v-for="option in MODE_OPTIONS"
          :key="option.value"
          type="button"
          :aria-pressed="value.mode === option.value"
          :class="cn(
            'lg-btn shrink-0 px-4 rounded-full font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)]',
            'h-7 text-xs',
            value.mode === option.value
              ? 'lg-segment-active bg-white/90 text-text-main dark:bg-white/12'
              : 'text-text-muted hover:text-text-main',
          )"
          @click="onModeChange(option.value)"
        >{{ option.label }}</button>
      </div>
    </div>

    <div v-if="hasLimit" class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      <Input
        :id="`${idPrefix}-limit-amount`"
        :label="value.mode === 'usd' ? 'Amount (USD)' : 'Amount (tokens)'"
        type="number"
        :input-mode="value.mode === 'usd' ? 'decimal' : 'numeric'"
        min="0"
        :step="value.mode === 'usd' ? '0.01' : '1000'"
        :icon="value.mode === 'usd' ? 'attach_money' : 'data_usage'"
        :placeholder="value.mode === 'usd' ? '10.00' : '1000000'"
        :model-value="value.amount"
        @input="set({ amount: $event.target.value })"
      />
      <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
      <div class="flex flex-col gap-1.5">
        <label :for="`${idPrefix}-limit-reset`" class="text-sm font-medium text-text-main">Resets</label>
        <div class="relative">
          <select
            :id="`${idPrefix}-limit-reset`"
            :value="value.reset"
            class="w-full py-2.5 px-3.5 pr-10 text-sm text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm"
            @change="set({ reset: $event.target.value })"
          >
            <option v-for="o in RESET_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
          </select>
        </div>
      </div>
    </div>

    <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      <div class="flex flex-col gap-1.5">
        <label :for="`${idPrefix}-expiry`" class="text-sm font-medium text-text-main">Expires</label>
        <div class="relative">
          <select
            :id="`${idPrefix}-expiry`"
            :value="value.expiry"
            class="w-full py-2.5 px-3.5 pr-10 text-sm text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed text-[16px] sm:text-sm"
            @change="set({ expiry: $event.target.value })"
          >
            <option v-for="o in EXPIRY_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
          </select>
        </div>
      </div>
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

function formatLimitAmount(type, n, { unit = true } = {}) {
  const value = Number(n) || 0;
  if (type === "tokens") {
    const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(value);
    return unit ? `${compact} tokens` : compact;
  }
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(value);
}

const pad = (n) => String(n).padStart(2, "0");
const toDateInput = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

export function limitFormFromKey(key) {
  const expires = key?.expiresAt ? new Date(key.expiresAt) : null;
  return {
    mode: key?.limit?.type || NO_LIMIT,
    amount: key?.limit ? String(key.limit.value) : "",
    reset: key?.limit?.reset || KEY_LIMIT_DEFAULT_RESET,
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

export function limitFormError(form) {
  if (form.mode !== NO_LIMIT) {
    const n = Number(form.amount);
    if (form.amount === "" || !Number.isFinite(n) || n <= 0) return "Enter a limit greater than 0.";
    if (form.mode === "tokens" && !Number.isInteger(n)) return "Token limit must be a whole number.";
    if (n > KEY_LIMIT_MAX[form.mode]) return `Limit must be at most ${formatLimitAmount(form.mode, KEY_LIMIT_MAX[form.mode])}.`;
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
  return {
    limit: form.mode === NO_LIMIT ? null : { type: form.mode, value: Number(form.amount), reset: form.reset },
    expiresAt: expires ? expires.toISOString() : null,
  };
}
</script>
