<!-- ponytail: port 1:1 dari 9router ProviderLimits/QuotaTable.js (paginasi lokal 10 baris, sortMode, hide-quota callback). -->
<script setup>
import { computed, ref, watch } from "vue";
import { cn } from "@/shared/utils/cn.js";
import { formatResetTime, getRemainingPercentage } from "./utils.vue";

const PAGE_SIZE = 10;

/**
 * Format reset time display (Today, 12:00 PM)
 */
function formatResetTimeDisplay(resetTime) {
  if (!resetTime) return null;
  try {
    const date = new Date(resetTime);
    const now = new Date();
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    const tomorrow = new Date(today);
    tomorrow.setDate(tomorrow.getDate() + 1);

    let dayStr = "";
    if (date >= today && date < tomorrow) {
      dayStr = "Today";
    } else if (date >= tomorrow && date < new Date(tomorrow.getTime() + 24 * 60 * 60 * 1000)) {
      dayStr = "Tomorrow";
    } else {
      dayStr = date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
    }

    const timeStr = date.toLocaleTimeString("en-US", {
      hour: "numeric",
      minute: "2-digit",
      hour12: true,
    });

    return `${dayStr}, ${timeStr}`;
  } catch {
    return null;
  }
}

/**
 * Get color classes based on remaining percentage
 */
function getColorClasses(remainingPercentage) {
  if (remainingPercentage > 70) {
    return { text: "text-green-600 dark:text-green-400", bg: "bg-green-500", bgLight: "bg-green-500/10", emoji: "🟢" };
  }
  if (remainingPercentage >= 30) {
    return { text: "text-yellow-600 dark:text-yellow-400", bg: "bg-yellow-500", bgLight: "bg-yellow-500/10", emoji: "🟡" };
  }
  return { text: "text-red-600 dark:text-red-400", bg: "bg-red-500", bgLight: "bg-red-500/10", emoji: "🔴" };
}

function sortQuotas(quotas, sortMode) {
  if (sortMode === "remaining-asc") {
    return [...quotas].sort((a, b) => a.remaining - b.remaining || a.name.localeCompare(b.name));
  }
  if (sortMode === "remaining-desc") {
    return [...quotas].sort((a, b) => b.remaining - a.remaining || a.name.localeCompare(b.name));
  }
  return quotas;
}

const props = defineProps({
  quotas: { type: Array, default: () => [] },
  compact: { type: Boolean, default: false },
  sortMode: { type: String, default: "default" },
  showSortLabel: { type: Boolean, default: false },
  onHideQuota: { type: Function, default: null },
});

const emit = defineEmits(["hide-quota"]);

const page = ref(1);

const normalizedQuotas = computed(() =>
  props.quotas.map((quota, index) => ({
    ...quota,
    index,
    remaining: getRemainingPercentage(quota),
  })),
);

const sortedQuotas = computed(() => sortQuotas(normalizedQuotas.value, props.sortMode));
const totalPages = computed(() => Math.max(1, Math.ceil(sortedQuotas.value.length / PAGE_SIZE)));

watch([() => props.sortMode, () => props.quotas], () => {
  page.value = 1;
});
watch(totalPages, (next) => {
  if (page.value > next) page.value = next;
});

const currentPageRows = computed(() => sortedQuotas.value.slice((page.value - 1) * PAGE_SIZE, page.value * PAGE_SIZE));
const pageStart = computed(() => (sortedQuotas.value.length === 0 ? 0 : (page.value - 1) * PAGE_SIZE + 1));
const pageEnd = computed(() => Math.min(page.value * PAGE_SIZE, sortedQuotas.value.length));

const cellPad = computed(() => (props.compact ? "py-0.5 px-1.5" : "py-2 px-3"));
const nameText = computed(() => (props.compact ? "text-[11px]" : "text-sm"));
const resetPrimary = computed(() => (props.compact ? "text-[11px]" : "text-sm"));
const resetSecondary = computed(() => (props.compact ? "text-[10px] leading-tight" : "text-xs"));
const sortLabel = "Sorted by account remaining";
const hasHideAction = computed(() => typeof props.onHideQuota === "function");

function quotaColors(quota) {
  const isCreditBalance = quota.isCreditBalance === true;
  if (isCreditBalance) {
    return { text: "text-blue-600 dark:text-blue-400", bg: "bg-blue-500", bgLight: "bg-blue-500/10", emoji: "💰" };
  }
  return getColorClasses(quota.colorPercentage ?? quota.remaining);
}

function countdownFor(quota) {
  // Qoder flags open-ended plans with `neverExpires` — return "-" rather than an empty countdown.
  return quota.neverExpires ? "-" : formatResetTime(quota.resetAt);
}
function seeDetailsFor(quota) {
  return !quota.neverExpires && !quota.resetAt && Boolean(quota.detailUrl);
}
function resetDisplayFor(quota) {
  if (quota.emptyMessage) return quota.emptyMessage;
  if (quota.neverExpires) return "Never expires";
  if (seeDetailsFor(quota)) return "See details";
  return formatResetTimeDisplay(quota.resetAt);
}
function resetSecondaryTextFor(quota) {
  return seeDetailsFor(quota) && quota.detailUrl ? quota.detailUrl : resetDisplayFor(quota);
}
function countdownLabelFor(quota, countdown) {
  // recurring defaults true; bonus/one-shot packs set recurring:false ("expires").
  const recurring = quota.recurring !== false;
  return recurring ? `in ${countdown}` : `expires in ${countdown}`;
}

function onHideQuota(quota) {
  if (typeof props.onHideQuota === "function") props.onHideQuota(quota);
  emit("hide-quota", quota);
}
</script>

<template>
  <div v-if="quotas && quotas.length" class="space-y-2">
    <div v-if="showSortLabel" class="flex justify-end">
      <div class="rounded-md border border-black/10 bg-black/[0.02] px-2 py-1 text-[10px] text-text-muted dark:border-white/10 dark:bg-white/[0.03]">
        {{ sortLabel }}
      </div>
    </div>

    <div class="space-y-px">
      <div
        v-for="quota in currentPageRows"
        :key="`${quota.name}-${quota.index}`"
        :class="cn(`flex items-center gap-2 hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors`, cellPad)"
      >
        <!-- Name -->
        <div class="flex w-36 min-w-0 items-center gap-1.5">
          <span class="shrink-0 text-[10px]">{{ quotaColors(quota).emoji }}</span>
          <span :class="cn(`${nameText} font-medium text-text-primary truncate`)">{{ quota.name }}</span>
        </div>

        <!-- Progress + used/total -->
        <div :class="cn('min-w-0 flex-1', compact ? 'space-y-0.5' : 'space-y-1.5')">
          <div
            v-if="quota.unlimited !== true && quota.isCreditBalance !== true"
            role="progressbar"
            :aria-label="`${quota.name} remaining`"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="Math.max(0, Math.min(100, Math.round(quota.remaining)))"
            :class="cn(`${compact ? 'h-1' : 'h-1.5'} rounded-full overflow-hidden border ${quotaColors(quota).bgLight}`, quota.remaining === 0 ? 'border-border' : 'border-transparent')"
          >
            <div
              :class="cn(`h-full transition-all duration-300 ${quotaColors(quota).bg}`)"
              :style="{ width: `${Math.min(quota.remaining, 100)}%` }"
            />
          </div>

          <div :class="cn(`flex items-center justify-between gap-1 min-w-0 ${compact ? 'text-[10px]' : 'text-xs'}`)">
            <span
              class="truncate tabular-nums text-text-muted"
              :title="
                quota.unlimited === true
                  ? `${quota.used.toLocaleString()} used · Unlimited`
                  : quota.isCreditBalance === true
                    ? `Credit balance: ${Number(quota.total || 0).toFixed(2)} ${quota.currency || ''}`
                    : `${quota.used.toLocaleString()} / ${quota.total > 0 ? quota.total.toLocaleString() : '∞'}`
              "
            >
              <template v-if="quota.unlimited === true">{{ quota.used.toLocaleString() }} used · Unlimited</template>
              <template v-else-if="quota.isCreditBalance === true">Credit: {{ Number(quota.total || 0).toFixed(2) }} {{ quota.currency || "" }}</template>
              <template v-else>{{ quota.used.toLocaleString() }} / {{ quota.total > 0 ? quota.total.toLocaleString() : "∞" }}{{ quota.unit ? ` ${quota.unit}` : "" }}</template>
            </span>
            <span
              :class="cn(`font-medium tabular-nums shrink-0 ${quota.unlimited === true ? 'text-green-600 dark:text-green-400' : quota.isCreditBalance === true ? 'text-blue-600 dark:text-blue-400' : quotaColors(quota).text}`)"
            >
              <template v-if="quota.unlimited === true">Unlimited</template>
              <template v-else-if="quota.isCreditBalance !== true">{{ quota.remaining }}%</template>
            </span>
          </div>
        </div>

        <!-- Reset time -->
        <div class="min-w-0 shrink">
          <template v-if="countdownFor(quota) !== '-' || resetDisplayFor(quota)">
            <div
              v-if="compact"
              :class="cn(`${resetPrimary} text-text-primary font-medium truncate`)"
              :title="resetSecondaryTextFor(quota) || ''"
            >
              <template v-if="countdownFor(quota) !== '-'">{{ countdownLabelFor(quota, countdownFor(quota)) }}</template>
              <a
                v-else-if="seeDetailsFor(quota)"
                :href="quota.detailUrl"
                target="_blank"
                rel="noopener noreferrer"
                :class="cn(`${resetPrimary} inline-flex items-center gap-0.5 hover:text-text-primary hover:underline`)"
                :title="`Open usage details: ${resetSecondaryTextFor(quota)}`"
                :aria-label="`Open usage details for ${quota.name}`"
              >
                {{ resetDisplayFor(quota) }}
                <span class="material-symbols-outlined text-[12px]">open_in_new</span>
              </a>
              <template v-else>{{ resetDisplayFor(quota) }}</template>
            </div>
            <div v-else class="min-w-0 space-y-0.5">
              <div v-if="countdownFor(quota) !== '-'" :class="cn(`${resetPrimary} text-text-primary font-medium truncate`)">
                {{ countdownLabelFor(quota, countdownFor(quota)) }}
              </div>
              <div v-if="resetDisplayFor(quota)" :class="cn(`${resetSecondary} text-text-muted truncate`)">
                <a
                  v-if="seeDetailsFor(quota)"
                  :href="quota.detailUrl"
                  target="_blank"
                  rel="noopener noreferrer"
                  :class="cn(`${resetSecondary} inline-flex items-center gap-0.5 hover:text-text-primary hover:underline`)"
                  :title="`Open usage details: ${resetSecondaryTextFor(quota)}`"
                  :aria-label="`Open usage details for ${quota.name}`"
                >
                  {{ resetDisplayFor(quota) }}
                  <span class="material-symbols-outlined text-[12px]">open_in_new</span>
                </a>
                <template v-else>{{ resetDisplayFor(quota) }}</template>
              </div>
            </div>
          </template>
          <div v-else :class="cn(`${resetPrimary} text-text-muted italic`)">N/A</div>
        </div>

        <!-- Hide action -->
        <button
          v-if="hasHideAction"
          type="button"
          :class="cn(`inline-flex shrink-0 items-center justify-center rounded-md text-text-muted transition-colors hover:bg-black/5 hover:text-text-primary dark:hover:bg-white/5 ${compact ? 'h-5 w-5' : 'h-8 w-8'}`)"
          title="Hide this quota row"
          :aria-label="`Hide quota ${quota.name}`"
          @click="onHideQuota(quota)"
        >
          <span class="material-symbols-outlined text-[15px]">visibility_off</span>
        </button>
      </div>
    </div>

    <div v-if="totalPages > 1" class="rounded-md border border-black/10 bg-black/[0.02] px-2 py-1.5 dark:border-white/10 dark:bg-white/[0.03]">
      <div class="flex items-center justify-between gap-2 text-[10px] text-text-muted">
        <span>Showing {{ pageStart }}-{{ pageEnd }} of {{ sortedQuotas.length }}</span>
        <span>Page {{ page }} / {{ totalPages }}</span>
      </div>
      <div class="mt-1.5 flex items-center justify-end gap-1">
        <button
          type="button"
          class="flex h-8 items-center rounded-md border border-border px-2 text-[10px] tabular-nums text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:hover:bg-white/5"
          :disabled="page === 1"
          @click="page = Math.max(1, page - 1)"
        >Prev</button>
        <button
          type="button"
          class="flex h-8 items-center rounded-md border border-border px-2 text-[10px] tabular-nums text-text-primary transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-40 dark:hover:bg-white/5"
          :disabled="page === totalPages"
          @click="page = Math.min(totalPages, page + 1)"
        >Next</button>
      </div>
    </div>
  </div>
</template>
