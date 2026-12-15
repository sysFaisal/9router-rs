<!-- ponytail: port 1:1 dari 9router 0.5.123 (chunk 5497): Skeleton bg-surface-2 tanpa rounded, CardSkeleton p-6 rounded-[14px] border border-border-subtle bg-surface shadow-[var(--shadow-soft)]. Named export Spinner/PageLoading/Skeleton/CardSkeleton asal -> varian prop type. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  type: { type: String, default: "spinner" },
  size: { type: String, default: "md" },
  message: { type: String, default: "Loading..." },
  className: { type: String, default: undefined },
});

const sizes = { sm: "size-4", md: "size-6", lg: "size-8", xl: "size-12" };
const spinnerClass = computed(() => cn("material-symbols-outlined animate-spin text-brand-600", sizes[props.size], props.className));
</script>

<template>
  <div v-if="type === 'page'" class="fixed inset-0 z-50 flex flex-col items-center justify-center bg-bg">
    <span :class="cn('material-symbols-outlined animate-spin text-brand-600', sizes.xl)">progress_activity</span>
    <p class="mt-4 text-text-muted">{{ message }}</p>
  </div>
  <div v-else-if="type === 'skeleton'" v-bind="$attrs" :class="cn('animate-pulse bg-surface-2', className)" />
  <div v-else-if="type === 'card'" class="p-6 rounded-[14px] border border-border-subtle bg-surface shadow-[var(--shadow-soft)]">
    <div class="flex items-center justify-between mb-4">
      <div class="animate-pulse bg-surface-2 h-4 w-24" />
      <div class="animate-pulse bg-surface-2 size-10 rounded-[10px]" />
    </div>
    <div class="animate-pulse bg-surface-2 h-8 w-16 mb-2" />
    <div class="animate-pulse bg-surface-2 h-3 w-20" />
  </div>
  <span v-else :class="spinnerClass">progress_activity</span>
</template>
