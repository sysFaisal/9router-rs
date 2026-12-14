<!-- ponytail: port 1:1 dari 9router ProviderLimits/QuotaProgressBar.js (props percentage dipakai sebagai remaining). -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";
import { formatResetTime } from "./utils.vue";

// Calculate color based on remaining percentage
function getColorClasses(remainingPercentage) {
  if (remainingPercentage > 70) {
    return { text: "text-green-500", bg: "bg-green-500", bgLight: "bg-green-500/10", emoji: "🟢" };
  }
  if (remainingPercentage >= 30) {
    return { text: "text-yellow-500", bg: "bg-yellow-500", bgLight: "bg-yellow-500/10", emoji: "🟡" };
  }
  // 0-29% including 0% (out of quota) - show red
  return { text: "text-red-500", bg: "bg-red-500", bgLight: "bg-red-500/10", emoji: "🔴" };
}

// Format reset time display
function formatResetTimeDisplay(resetTime) {
  if (!resetTime) return null;
  try {
    const resetDate = new Date(resetTime);
    const now = new Date();
    const isToday = resetDate.toDateString() === now.toDateString();
    const isTomorrow = resetDate.toDateString() === new Date(now.getTime() + 86400000).toDateString();
    const timeStr = resetDate.toLocaleTimeString(undefined, {
      hour: "2-digit",
      minute: "2-digit",
      hour12: true,
    });
    if (isToday) return `Today, ${timeStr}`;
    if (isTomorrow) return `Tomorrow, ${timeStr}`;
    return resetDate.toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      hour12: true,
    });
  } catch {
    return null;
  }
}

const props = defineProps({
  percentage: { type: Number, default: 0 },
  label: { type: String, default: "" },
  used: { type: Number, default: 0 },
  total: { type: Number, default: 0 },
  unlimited: { type: Boolean, default: false },
  resetTime: { type: [String, Date], default: null },
  recurring: { type: Boolean, default: true },
});

const colors = computed(() => getColorClasses(props.percentage));
const countdown = computed(() => formatResetTime(props.resetTime));
const resetDisplay = computed(() => formatResetTimeDisplay(props.resetTime));
// recurring defaults true. One-shot packs set recurring:false: resetTime is a hard expiry, so word it as "expires".
const resetWord = computed(() => (props.recurring ? "Reset" : "Expires"));
// percentage is already remaining percentage (from ProviderLimitCard)
const remaining = computed(() => props.percentage);
</script>

<template>
  <div class="space-y-2">
    <!-- Label and percentage -->
    <div class="flex items-center justify-between text-sm">
      <span class="font-semibold text-text-primary">{{ label }}</span>
      <div class="flex items-center gap-1.5">
        <span class="text-xs">{{ colors.emoji }}</span>
        <span :class="cn('font-medium', colors.text)">{{ remaining }}%</span>
      </div>
    </div>

    <!-- Progress bar -->
    <div v-if="!unlimited" :class="cn('h-2 rounded-full overflow-hidden', colors.bgLight)">
      <div
        :class="cn('h-full transition-all duration-300', colors.bg)"
        :style="{ width: `${Math.min(remaining, 100)}%` }"
      />
    </div>

    <!-- Usage details and countdown -->
    <div class="flex items-center justify-between text-xs text-text-muted">
      <span>{{ used.toLocaleString() }} / {{ total.toLocaleString() }} requests</span>
      <div v-if="countdown !== '-'" class="flex items-center gap-1">
        <span>•</span>
        <span class="font-medium">{{ resetWord }} in {{ countdown }}</span>
      </div>
    </div>

    <!-- Reset time display -->
    <div v-if="resetDisplay" class="text-xs text-text-muted/70">
      {{ resetWord }} at {{ resetDisplay }}
    </div>
  </div>
</template>
