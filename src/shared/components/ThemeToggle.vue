<!-- ponytail: port 1:1 dari 9router src/shared/components/ThemeToggle.js -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";
import { useTheme } from "@/shared/hooks/useTheme.js";

const props = defineProps({
  variant: { type: String, default: "default" },
  className: { type: String, default: undefined },
});

const { isDark, toggleTheme } = useTheme();

const variants = {
  default: cn(
    "flex items-center justify-center size-8 rounded-full",
    "text-text-muted hover:text-text-main",
    "hover:bg-white/45 dark:hover:bg-white/8 transition-colors",
  ),
  card: cn(
    "flex items-center justify-center size-11 rounded-full",
    "lg-glass lg-interactive",
    "text-text-muted hover:text-brand-600",
    "group",
  ),
};

const classes = computed(() => cn(variants[props.variant], props.className));
const label = computed(() => `Switch to ${isDark.value ? "light" : "dark"} mode`);
</script>

<template>
  <button
    type="button"
    :class="classes"
    :aria-label="label"
    :title="label"
    @click="toggleTheme"
  >
    <span
      :class="cn('material-symbols-outlined', props.variant === 'card' && 'transition-transform duration-300 group-hover:rotate-12')"
      style="font-size: 18px"
    >
      {{ isDark ? "light_mode" : "dark_mode" }}
    </span>
  </button>
</template>
