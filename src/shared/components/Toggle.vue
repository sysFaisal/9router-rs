<!-- ponytail: port 1:1 dari 9router src/shared/components/Toggle.js. v-model = checked/onChange asal. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  modelValue: { type: Boolean, default: undefined },
  checked: { type: Boolean, default: false },
  label: { type: String, default: undefined },
  description: { type: String, default: undefined },
  title: { type: String, default: undefined },
  disabled: { type: Boolean, default: false },
  size: { type: String, default: "md" },
  className: { type: String, default: undefined },
});

const emit = defineEmits(["update:modelValue", "change"]);

const isChecked = computed(() => (props.modelValue !== undefined ? props.modelValue : props.checked));

const sizes = {
  sm: { track: "w-8 h-4", thumb: "size-3", translate: "translate-x-4" },
  md: { track: "w-11 h-6", thumb: "size-5", translate: "translate-x-5" },
  lg: { track: "w-14 h-7", thumb: "size-6", translate: "translate-x-7" },
};

function handleClick() {
  if (props.disabled) return;
  const next = !isChecked.value;
  emit("update:modelValue", next);
  emit("change", next);
}
</script>

<template>
  <div :class="cn('flex items-center gap-3', disabled && 'opacity-50 cursor-not-allowed', className)">
    <button
      type="button"
      role="switch"
      :aria-checked="isChecked"
      :aria-label="label || title || description || 'Toggle'"
      :title="title"
      :disabled="disabled"
      :class="cn(
        'relative inline-flex shrink-0 cursor-pointer rounded-full',
        \"before:absolute before:-inset-2.5 before:content-['']\",
        'transition-all duration-300 [transition-timing-function:var(--lg-ease-spring)]',
        'focus:outline-none focus:ring-2 focus:ring-brand-500/30',
        isChecked ? 'bg-brand-600' : 'lg-inset',
        sizes[size].track,
        disabled && 'cursor-not-allowed',
      )"
      @click="handleClick"
    >
      <span
        :class="cn(
          'pointer-events-none inline-block rounded-full bg-white shadow-[0_1px_2px_rgba(0,0,0,0.20)]',
          'transform transition duration-300 [transition-timing-function:var(--lg-ease-spring)]',
          isChecked ? sizes[size].translate : 'translate-x-0.5',
          sizes[size].thumb,
          'mt-0.5',
        )"
      />
    </button>
    <div v-if="label || description" class="flex flex-col">
      <span v-if="label" class="text-sm font-medium text-text-main">{{ label }}</span>
      <span v-if="description" class="text-xs text-text-muted">{{ description }}</span>
    </div>
  </div>
</template>
