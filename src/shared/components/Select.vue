<!-- ponytail: port 1:1 dari 9router src/shared/components/Select.js. v-model (modelValue) = value/onChange asal; emit update:modelValue + change(target.value) + input/change event untuk caller Vue & azure-like event.target.value. Prop value juga diterima sebagai alias. Opsi dinormalisasi dari [{value,label}] atau primitif. Atribut diteruskan ke <select> kecuali id. -->
<script setup>
import { computed, useAttrs, useId } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  modelValue: { type: [String, Number, Boolean], default: undefined },
  value: { type: [String, Number, Boolean], default: undefined },
  label: { type: String, default: undefined },
  options: { type: Array, default: () => [] },
  placeholder: { type: String, default: "Select an option" },
  error: { type: String, default: undefined },
  hint: { type: String, default: undefined },
  disabled: { type: Boolean, default: false },
  required: { type: Boolean, default: false },
  className: { type: String, default: undefined },
  selectClassName: { type: String, default: undefined },
  id: { type: String, default: undefined },
});

const emit = defineEmits(["update:modelValue", "input", "change"]);

const attrs = useAttrs();
defineOptions({ inheritAttrs: false });

const generatedId = useId();
const selectId = computed(() => props.id || generatedId);
const errorId = computed(() => `${selectId.value}-error`);
const hintId = computed(() => `${selectId.value}-hint`);
const describedBy = computed(() => {
  const fromAttrs = attrs["aria-describedby"];
  return (
    [props.error ? errorId.value : null, props.hint && !props.error ? hintId.value : null, fromAttrs]
      .filter(Boolean)
      .join(" ") || undefined
  );
});

const currentValue = computed(() => (props.modelValue !== undefined ? props.modelValue : props.value));

const normalizedOptions = computed(() =>
  (props.options || []).map((option) =>
    option && typeof option === "object" && "value" in option
      ? option
      : { value: option, label: option },
  ),
);

function onChange(event) {
  const value = event.target.value;
  emit("update:modelValue", value);
  emit("input", event);
  // ponytail: asal onChange(event).target.value — di Vue emit change membawa value string (pola Toggle/Pagination); caller event-style tetap bisa pakai @input.
  emit("change", value);
}
</script>

<template>
  <div :class="cn('flex flex-col gap-1.5', className)">
    <label v-if="label" :for="selectId" class="text-sm font-medium text-text-main">
      {{ label }}<span v-if="required" class="text-red-500 ml-1">*</span>
    </label>
    <div class="relative">
      <select
        v-bind="attrs"
        :id="selectId"
        :value="currentValue"
        :disabled="disabled"
        :required="required"
        :aria-required="required || undefined"
        :aria-invalid="error ? true : undefined"
        :aria-describedby="describedBy"
        :aria-errormessage="error ? errorId : undefined"
        :class="cn(
          'w-full py-2.5 px-3.5 pr-10 text-sm text-text-main',
          'lg-inset rounded-[14px] appearance-none',
          'focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8',
          'transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed',
          'text-[16px] sm:text-sm',
          error && 'ring-1 ring-red-500 focus:ring-2 focus:ring-red-500/40 border-red-500/40',
          selectClassName,
        )"
        @change="onChange"
        @input="(e) => emit('input', e)"
      >
        <option value="" disabled>{{ placeholder }}</option>
        <option v-for="option in normalizedOptions" :key="String(option.value)" :value="option.value">
          {{ option.label }}
        </option>
      </select>
    </div>
    <p v-if="error" :id="errorId" role="alert" class="text-xs text-red-500 flex items-center gap-1">
      <span aria-hidden="true" class="material-symbols-outlined text-[14px]">error</span>{{ error }}
    </p>
    <p v-if="hint && !error" :id="hintId" class="text-xs text-text-muted">{{ hint }}</p>
  </div>
</template>
