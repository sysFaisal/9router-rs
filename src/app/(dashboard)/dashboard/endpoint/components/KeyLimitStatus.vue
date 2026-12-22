<!-- ponytail: port 1:1 dari 9router endpoint/components/KeyLimitStatus.js. Named export KeyLimitBadge/KeyLimitMeter asal -> varian prop `variant` (badge|meter). Konstanta apiKeys/keyLimits asal diduplikasi lokal (shared stub belum terport). -->
<script setup>
import { computed } from "vue";

const KEY_LIMIT_RESETS = [
  { value: "never", label: "Never", per: "in total" },
  { value: "daily", label: "Daily", per: "per day" },
  { value: "weekly", label: "Weekly", per: "per week" },
  { value: "monthly", label: "Monthly", per: "per month" },
];
const KEY_LIMIT_WARN_RATIO = 0.8;

function formatLimitAmount(type, n, { unit = true } = {}) {
  const value = Number(n) || 0;
  if (type === "tokens") {
    const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(value);
    return unit ? `${compact} tokens` : compact;
  }
  return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(value);
}

const fmtDate = (iso) => new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric" });
const fmtFullDate = (iso) => new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });

const props = defineProps({
  variant: { type: String, default: "meter" },
  status: { type: Object, default: null },
});

const showBadge = computed(() => props.variant === "badge" && !!props.status?.expired || props.variant === "badge" && !!props.status?.blocked);
const badgeLabel = computed(() => (props.status?.expired ? "Expired" : "Limit reached"));
const pct = computed(() => (props.status?.limit ? Math.min(100, Math.round(props.status.ratio * 100)) : 0));
const barColor = computed(() => {
  const s = props.status;
  if (!s?.limit) return "";
  return s.ratio >= 1 ? "bg-red-500" : s.ratio >= KEY_LIMIT_WARN_RATIO ? "bg-amber-500" : "bg-primary";
});
const resetLabel = computed(() => {
  const s = props.status;
  if (!s?.limit) return undefined;
  return s.resetsAt ? `resets ${fmtDate(s.resetsAt)}` : KEY_LIMIT_RESETS.find((r) => r.value === s.limit.reset)?.per;
});
</script>

<template>
  <template v-if="props.variant === 'badge'">
    <span
      v-if="showBadge"
      class="rounded-full bg-red-500/10 px-2 py-0.5 text-[10px] font-medium text-red-600 dark:text-red-400"
    >{{ badgeLabel }}</span>
  </template>
  <template v-else-if="status">
    <div
      v-if="status.limit"
      class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-text-muted"
      :title="`${formatLimitAmount(status.limit.type, status.used)} of ${formatLimitAmount(status.limit.type, status.limit.value)} used (${pct}%)`"
    >
      <div
        role="progressbar"
        aria-label="Usage limit"
        :aria-valuemin="0"
        :aria-valuemax="100"
        :aria-valuenow="pct"
        class="h-1.5 w-20 overflow-hidden rounded-full bg-black/5 dark:bg-white/10"
      >
        <div :class="['h-full rounded-full', barColor]" :style="{ width: `${pct}%` }" />
      </div>
      <span class="tabular-nums">{{ formatLimitAmount(status.limit.type, status.used, { unit: false }) }} / {{ formatLimitAmount(status.limit.type, status.limit.value) }}</span>
      <span>· {{ resetLabel }}</span>
    </div>
    <span
      v-if="status.expiresAt"
      :class="['text-xs', status.expired ? 'text-red-600 dark:text-red-400' : 'text-text-muted']"
    >{{ status.expired ? "Expired" : "Expires" }} {{ fmtFullDate(status.expiresAt) }}</span>
  </template>
</template>
