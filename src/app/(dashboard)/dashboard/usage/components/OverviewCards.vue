<!-- ponytail: port 1:1 dari 9router usage/components/OverviewCards.js. Berbasis props `stats` (asal); default preview lokal kecil bila caller tidak memberi props. -->
<script setup>
import Card from "@/shared/components/Card.vue";

const props = defineProps({
  stats: {
    type: Object,
    default: () => ({
      totalRequests: 12480,
      totalPromptTokens: 8432000,
      totalCachedTokens: 2104900,
      totalCompletionTokens: 1987600,
      totalCost: 42.18,
    }),
  },
});

const fmt = (n) => new Intl.NumberFormat().format(n || 0);
const fmtCost = (n) => `$${(n || 0).toFixed(2)}`;
</script>

<template>
  <div class="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-5 sm:gap-4">
    <Card class-name="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
      <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">Total Requests</span>
      <span class="w-full truncate text-lg font-bold text-text-main tabular-nums xl:text-xl" :title="fmt(props.stats.totalRequests)">{{ fmt(props.stats.totalRequests) }}</span>
    </Card>
    <Card class-name="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
      <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">Total Input Tokens</span>
      <span class="w-full truncate text-lg font-bold text-primary tabular-nums xl:text-xl" :title="fmt(props.stats.totalPromptTokens)">{{ fmt(props.stats.totalPromptTokens) }}</span>
    </Card>
    <Card class-name="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
      <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">Cached Tokens</span>
      <span class="w-full truncate text-lg font-bold text-info tabular-nums xl:text-xl" :title="fmt(props.stats.totalCachedTokens)">{{ fmt(props.stats.totalCachedTokens) }}</span>
    </Card>
    <Card class-name="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
      <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">Output Tokens</span>
      <span class="w-full truncate text-lg font-bold text-success tabular-nums xl:text-xl" :title="fmt(props.stats.totalCompletionTokens)">{{ fmt(props.stats.totalCompletionTokens) }}</span>
    </Card>
    <Card class-name="flex min-w-0 flex-col items-center text-center gap-1 px-3 py-3 sm:px-4">
      <span class="text-text-muted text-xs uppercase font-semibold sm:text-sm">Est. Cost</span>
      <span class="w-full truncate text-lg font-bold text-warning tabular-nums xl:text-xl" :title="`~${fmtCost(props.stats.totalCost)}`">~{{ fmtCost(props.stats.totalCost) }}</span>
      <span class="text-[10px] text-text-muted">Estimated, not actual billing</span>
    </Card>
  </div>
</template>
