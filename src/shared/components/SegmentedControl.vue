<!-- ponytail: port 1:1 dari 9router src/shared/components/SegmentedControl.js. v-model (modelValue) = value/onChange asal; emit update:modelValue + change(value). Prop value/onChange fungsi diterima sebagai alias. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  modelValue: { type: [String, Number, Boolean], default: undefined },
  value: { type: [String, Number, Boolean], default: undefined },
  onChange: { type: Function, default: undefined },
  options: { type: Array, default: () => [] },
  size: { type: String, default: "md" },
  ariaLabel: { type: String, default: "View" },
  className: { type: String, default: undefined },
});

const emit = defineEmits(["update:modelValue", "change"]);

const sizes = {
  sm: "h-7 text-xs",
  md: "h-9 text-sm",
  lg: "h-11 text-base",
};

const currentValue = computed(() => (props.modelValue !== undefined ? props.modelValue : props.value));

function select(option) {
  if (typeof props.onChange === "function") props.onChange(option.value);
  emit("update:modelValue", option.value);
  emit("change", option.value);
}
</script>

<template>
  <div
    role="group"
    :aria-label="ariaLabel"
    :class="cn('inline-flex items-center p-1 rounded-full overflow-x-auto lg-inset', className)"
  >
    <button
      v-for="option in options"
      :key="String(option.value)"
      type="button"
      :aria-pressed="currentValue === option.value"
      :class="cn(
        'lg-btn shrink-0 px-4 rounded-full font-medium transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)]',
        sizes[size],
        currentValue === option.value
          ? 'lg-segment-active bg-white/90 text-text-main dark:bg-white/12'
          : 'text-text-muted hover:text-text-main',
      )"
      @click="select(option)"
    >
      <span v-if="option.icon" class="material-symbols-outlined text-[16px] mr-1.5">{{ option.icon }}</span>
      {{ option.label }}
    </button>
  </div>
</template>
