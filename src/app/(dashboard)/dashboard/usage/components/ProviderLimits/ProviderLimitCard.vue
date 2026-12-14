<!-- ponytail: port 1:1 dari 9router ProviderLimits/ProviderLimitCard.js. Refresh lokal (refreshing state) dipertahankan sebagai visual; onRefresh asal dari caller — di slice statis tombol hanya memicu handler lokal tanpa fetch/sukses palsu. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Badge from "@/shared/components/Badge.vue";
import QuotaProgressBar from "./QuotaProgressBar.vue";
import { calculatePercentage } from "./utils.vue";

const planVariants = {
  free: "default",
  pro: "primary",
  ultra: "success",
  enterprise: "info",
};

const props = defineProps({
  provider: { type: String, default: "" },
  name: { type: String, default: "" },
  plan: { type: String, default: "" },
  quotas: { type: Array, default: () => [] },
  message: { type: String, default: null },
  loading: { type: Boolean, default: false },
  error: { type: String, default: null },
  onRefresh: { type: Function, default: null },
});

const emit = defineEmits(["refresh"]);

const refreshing = ref(false);

async function handleRefresh() {
  if (refreshing.value) return;
  // ponytail: refresh non-operasional di slice statis — hanya state visual lokal.
  if (typeof props.onRefresh === "function") {
    refreshing.value = true;
    try {
      await props.onRefresh();
    } finally {
      refreshing.value = false;
    }
    return;
  }
  emit("refresh");
}

function getProviderColor() {
  const colors = {
    github: "#000000",
    antigravity: "#4285F4",
    codex: "#10A37F",
    kiro: "#FF9900",
    qoder: "#EC4899",
    "qoder-cn": "#EC4899",
    claude: "#D97757",
  };
  return colors[props.provider?.toLowerCase()] || "#6B7280";
}

const providerColor = computed(() => getProviderColor());
const planVariant = computed(() => planVariants[props.plan?.toLowerCase()] || "default");

function quotaPercentage(quota) {
  // For Antigravity, use remainingPercentage if available, otherwise calculate
  return quota.remainingPercentage !== undefined
    ? Math.round(((quota.total - quota.used) / quota.total) * 100)
    : calculatePercentage(quota.used, quota.total);
}
</script>

<template>
  <Card padding="md" class-name="flex flex-col gap-4">
    <!-- Header -->
    <div class="flex items-center justify-between">
      <div class="flex items-center gap-3">
        <!-- Provider Logo -->
        <div class="flex size-10 items-center justify-center rounded-lg p-1.5" :style="{ backgroundColor: `${providerColor}15` }">
          <ProviderIcon
            :src="`/providers/${provider}.png`"
            :alt="provider || 'Provider'"
            :size="40"
            class-name="object-contain rounded-lg"
            :fallback-text="provider?.slice(0, 2).toUpperCase() || 'PR'"
            :fallback-color="providerColor"
          />
        </div>
        <div>
          <h3 class="font-semibold text-text-primary">{{ name || provider }}</h3>
          <Badge v-if="plan" :variant="planVariant" size="xs">{{ plan }}</Badge>
        </div>
      </div>

      <!-- Refresh Button -->
      <button
        type="button"
        :disabled="refreshing || loading"
        class="rounded-lg p-2 transition-colors hover:bg-black/5 disabled:cursor-not-allowed disabled:opacity-50 dark:hover:bg-white/5"
        title="Refresh quota"
        aria-label="Refresh quota"
        @click="handleRefresh"
      >
        <span
          class="material-symbols-outlined text-[20px] text-text-muted"
          :class="refreshing || loading ? 'animate-spin' : ''"
        >refresh</span>
      </button>
    </div>

    <!-- Loading State -->
    <div v-if="loading" class="space-y-4">
      <div class="space-y-2">
        <div class="h-4 animate-pulse rounded bg-black/5 dark:bg-white/5" />
        <div class="h-2 animate-pulse rounded bg-black/5 dark:bg-white/5" />
      </div>
      <div class="space-y-2">
        <div class="h-4 animate-pulse rounded bg-black/5 dark:bg-white/5" />
        <div class="h-2 animate-pulse rounded bg-black/5 dark:bg-white/5" />
      </div>
    </div>

    <!-- Error State -->
    <div v-else-if="error" class="rounded-lg border border-red-500/20 bg-red-500/10 p-4">
      <div class="flex items-start gap-2">
        <span class="material-symbols-outlined text-[20px] text-red-500">error</span>
        <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
      </div>
    </div>

    <!-- Info Message (for providers without API) -->
    <div v-else-if="message" class="rounded-lg border border-blue-500/20 bg-blue-500/10 p-4">
      <div class="flex items-start gap-2">
        <span class="material-symbols-outlined text-[20px] text-blue-500">info</span>
        <p class="text-sm text-blue-600 dark:text-blue-400">{{ message }}</p>
      </div>
    </div>

    <!-- Quota Progress Bars -->
    <div v-else-if="quotas?.length > 0" class="space-y-4">
      <QuotaProgressBar
        v-for="(quota, index) in quotas"
        :key="`${quota.name}-${index}`"
        :label="quota.name"
        :used="quota.used"
        :total="quota.total"
        :percentage="quotaPercentage(quota)"
        :unlimited="quota.total === 0 || quota.total === null"
        :reset-time="quota.resetAt"
        :recurring="quota.recurring !== false"
      />
    </div>

    <!-- Empty State -->
    <div v-else class="py-8 text-center text-text-muted">
      <span class="material-symbols-outlined text-[48px] opacity-20">data_usage</span>
      <p class="mt-2 text-sm">No quota data available</p>
    </div>
  </Card>
</template>
