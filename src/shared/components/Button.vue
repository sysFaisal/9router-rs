<!-- ponytail: port 1:1 dari 9router src/shared/components/Button.js. Dipakai sebagai <Button> sekaligus masukan index barrel Fase 6. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const variants = {
  primary: "bg-brand-700 hover:bg-brand-800 text-white disabled:bg-surface-3 disabled:text-text-muted",
  secondary: "bg-surface-2 hover:bg-surface-3 border border-border text-text-main disabled:opacity-50",
  outline: "bg-transparent border border-border text-text-main hover:bg-black/[0.03] dark:hover:bg-white/[0.05]",
  ghost: "text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main",
  danger: "bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted",
  success: "bg-green-700 hover:bg-green-800 text-white disabled:bg-surface-3 disabled:text-text-muted",
};

const sizes = {
  xs: "h-6 px-2.5 text-[11px] rounded-md gap-1.5",
  sm: "h-7 px-3 text-xs rounded-md",
  md: "h-9 px-4 text-sm rounded-lg",
  lg: "h-11 px-6 text-sm rounded-lg",
};

const props = defineProps({
  variant: { type: String, default: "primary" },
  size: { type: String, default: "md" },
  type: { type: String, default: "button" },
  icon: { type: String, default: null },
  iconRight: { type: String, default: null },
  disabled: { type: Boolean, default: false },
  loading: { type: Boolean, default: false },
  fullWidth: { type: Boolean, default: false },
  className: { type: String, default: undefined },
});

const classes = computed(() =>
  cn(
    "lg-btn inline-flex items-center justify-center gap-2 font-medium cursor-pointer whitespace-nowrap",
    "transition-[color,background-color,border-color,opacity,transform] duration-150 ease-out",
    "active:scale-[0.97] disabled:opacity-50 disabled:cursor-not-allowed disabled:active:scale-100",
    variants[props.variant],
    sizes[props.size],
    props.fullWidth && "w-full",
    props.className,
  ),
);
const iconSizeClass = computed(() => (props.size === "xs" ? "text-[14px]" : "text-[18px]"));
</script>

<template>
  <button
    :type="type"
    :class="classes"
    :disabled="disabled || loading"
    v-bind="$attrs"
  >
    <span v-if="loading" aria-hidden="true" :class="cn('material-symbols-outlined animate-spin', iconSizeClass)">progress_activity</span>
    <span v-else-if="icon" aria-hidden="true" :class="cn('material-symbols-outlined', iconSizeClass)">{{ icon }}</span>
    <slot />
    <span v-if="iconRight && !loading" aria-hidden="true" :class="cn('material-symbols-outlined', iconSizeClass)">{{ iconRight }}</span>
  </button>
</template>
