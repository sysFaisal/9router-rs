<!-- ponytail: port 1:1 dari 9router src/shared/components/ProviderInfoCard.js. Semua data dari props config/provider/title pemanggil (tanpa hardcode provider halaman tertentu). -->
<script setup>
import { computed } from "vue";
import Card from "@/shared/components/Card.vue";
import { cn } from "@/shared/utils/cn.js";

// Only show fields user actually cares about
const FIELD_SCHEMA = {
  mode: { label: "Mode", format: (v) => v },
  defaultModel: { label: "Model", format: (v) => v, mono: true },
  baseUrl: { label: "Endpoint", format: (v) => v, isLink: true, mono: true },
  costPerQuery: { label: "Cost / call", format: (v) => (v === 0 ? "Free" : `$${v.toFixed(4)}`) },
  pricingUrl: { label: "Pricing", format: () => "View pricing", isLink: true },
  freeTier: { label: "Free tier", format: (v) => v },
  freeMonthlyQuota: { label: "Free quota", format: (v) => (v === 0 ? "—" : v >= 999999 ? "Unlimited" : `${v.toLocaleString()} / mo`) },
  searchTypes: { label: "Types", format: (v) => v.join(", ") },
  formats: { label: "Formats", format: (v) => v.join(", ") },
  maxMaxResults: { label: "Max results", format: (v) => v },
  maxCharacters: { label: "Max chars", format: (v) => v.toLocaleString() },
};

const props = defineProps({
  config: { type: Object, default: undefined },
  provider: { type: Object, default: undefined },
  title: { type: String, default: "Provider Info" },
});

const rows = computed(() => {
  if (!props.config) return [];
  return Object.entries(FIELD_SCHEMA)
    .filter(([key]) => props.config[key] !== undefined && props.config[key] !== null && props.config[key] !== "")
    .map(([key, schema]) => ({
      key,
      label: schema.label,
      value: schema.format(props.config[key]),
      isLink: schema.isLink,
      mono: schema.mono,
      raw: props.config[key],
    }));
});

const signupUrl = computed(() => props.provider?.notice?.apiKeyUrl || props.provider?.website);
const noticeText = computed(() => props.provider?.notice?.text);
</script>

<template>
  <Card v-if="config">
    <div class="flex items-center justify-between mb-3">
      <h2 class="text-lg font-semibold">{{ title }}</h2>
      <a
        v-if="signupUrl"
        :href="signupUrl"
        target="_blank"
        rel="noopener noreferrer"
        class="text-xs text-primary hover:underline inline-flex items-center gap-1"
      >
        <span class="material-symbols-outlined text-sm">open_in_new</span>
        Get API Key
      </a>
    </div>
    <div class="grid grid-cols-1 sm:grid-cols-2 gap-x-6 gap-y-2">
      <div v-for="r in rows" :key="r.key" class="flex items-center gap-3 min-w-0">
        <span class="text-xs text-text-muted w-28 shrink-0">{{ r.label }}</span>
        <a
          v-if="r.isLink"
          :href="r.raw"
          target="_blank"
          rel="noopener noreferrer"
          :class="cn('text-sm text-primary hover:underline truncate', r.mono && 'font-mono')"
        >
          {{ r.value }}
        </a>
        <span v-else :class="cn('text-sm text-text-main truncate', r.mono && 'font-mono')">{{ r.value }}</span>
      </div>
      <div v-if="noticeText" class="flex items-start gap-3 min-w-0 sm:col-span-2">
        <span class="text-xs text-text-muted w-28 shrink-0 mt-0.5">Notice</span>
        <span class="text-sm text-text-main leading-relaxed">{{ noticeText }}</span>
      </div>
    </div>
  </Card>
</template>
