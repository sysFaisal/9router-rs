<!-- ponytail: port 1:1 dari 9router src/shared/components/Badge.js -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const variants = {
  default: "bg-surface-2 text-text-muted",
  neutral: "bg-surface-2 text-text-muted",
  primary: "bg-brand-500/10 text-brand-700 dark:text-brand-300",
  success: "bg-green-500/10 text-green-700 dark:text-green-400",
  warning: "bg-amber-500/10 text-amber-700 dark:text-amber-400",
  error: "bg-red-500/10 text-red-700 dark:text-red-400",
  info: "bg-blue-500/10 text-blue-700 dark:text-blue-400",
};

const sizes = {
  sm: "px-2 py-0.5 text-[10px]",
  md: "px-2.5 py-1 text-xs",
  lg: "px-3 py-1.5 text-sm",
};

const dotColors = {
  success: "bg-green-500",
  warning: "bg-yellow-500",
  error: "bg-red-500",
  info: "bg-blue-500",
  primary: "bg-brand-500",
  default: "bg-gray-500",
};

const props = defineProps({
  variant: { type: String, default: "default" },
  size: { type: String, default: "md" },
  dot: { type: Boolean, default: false },
  icon: { type: String, default: undefined },
  className: { type: String, default: undefined },
});

const classes = computed(() =>
  cn(
    "inline-flex items-center gap-1.5 rounded-full font-semibold",
    "border border-black/[0.06] dark:border-white/10",
    variants[props.variant],
    sizes[props.size],
    props.className,
  ),
);
const dotClass = computed(() => cn("size-1.5 rounded-full", dotColors[props.variant]));
</script>

<template>
  <span :class="classes">
    <span v-if="dot" :class="dotClass" />
    <span v-if="icon" class="material-symbols-outlined text-[14px]">{{ icon }}</span>
    <slot />
  </span>
</template>
