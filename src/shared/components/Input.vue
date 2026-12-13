<!-- ponytail: port 1:1 dari 9router src/shared/components/Input.js. v-model = value/onChange asal; emit update:modelValue + input/change untuk caller. -->
<script setup>
import { computed, ref, useAttrs, useId } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  modelValue: { type: [String, Number], default: undefined },
  label: { type: String, default: undefined },
  type: { type: String, default: "text" },
  placeholder: { type: String, default: undefined },
  error: { type: String, default: undefined },
  hint: { type: String, default: undefined },
  icon: { type: String, default: undefined },
  disabled: { type: Boolean, default: false },
  required: { type: Boolean, default: false },
  className: { type: String, default: undefined },
  inputClassName: { type: String, default: undefined },
  // atribut diteruskan ke <input> kecuali id (dipakai label)
  id: { type: String, default: undefined },
});

const emit = defineEmits(["update:modelValue", "input", "change", "focus", "blur", "keydown"]);

const generatedId = useId();
const inputRef = ref(null);
const inputId = computed(() => props.id || generatedId);
const errorId = computed(() => `${inputId.value}-error`);
const hintId = computed(() => `${inputId.value}-hint`);
const describedBy = computed(() =>
  [props.error ? errorId.value : null, props.hint && !props.error ? hintId.value : null].filter(Boolean).join(" ") || undefined,
);

const canClear = computed(
  () =>
    !props.disabled &&
    !attrs.readOnly &&
    props.modelValue !== undefined &&
    props.modelValue !== null &&
    String(props.modelValue).length > 0,
);

const attrs = useAttrs();
defineOptions({ inheritAttrs: false });

function onInput(event) {
  emit("update:modelValue", event.target.value);
  emit("input", event);
}
function onChange(event) {
  emit("change", event);
}
function clear() {
  emit("update:modelValue", "");
  emit("input", { target: { value: "" } });
  inputRef.value?.focus();
}
</script>

<template>
  <div :class="cn('flex flex-col gap-1.5', className)">
    <label v-if="label" :for="inputId" class="text-sm font-medium text-text-main">
      {{ label }}<span v-if="required" class="text-red-500 ml-1">*</span>
    </label>
    <div class="relative">
      <div v-if="icon" class="absolute inset-y-0 left-0 flex items-center pl-3 pointer-events-none text-text-muted">
        <span class="material-symbols-outlined text-[20px]">{{ icon }}</span>
      </div>
      <input
        ref="inputRef"
        v-bind="attrs"
        :id="inputId"
        :type="type"
        :placeholder="placeholder"
        :value="modelValue"
        :disabled="disabled"
        :required="required"
        :aria-required="required || undefined"
        :aria-invalid="error ? true : undefined"
        :aria-describedby="describedBy"
        :aria-errormessage="error ? errorId : undefined"
        :class="cn(
          'w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset',
          'placeholder-text-muted/70',
          'focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8',
          'transition-all duration-200 ease-out disabled:opacity-50 disabled:cursor-not-allowed',
          'text-[16px] sm:text-sm',
          icon && 'pl-10',
          canClear && 'pr-10',
          error && 'ring-1 ring-red-500 focus:ring-2 focus:ring-red-500/40 border-red-500/40',
          inputClassName,
        )"
        @input="onInput"
        @change="onChange"
        @focus="emit('focus', $event)"
        @blur="emit('blur', $event)"
        @keydown="emit('keydown', $event)"
      />
      <button
        v-if="canClear"
        type="button"
        tabindex="-1"
        aria-label="Clear"
        class="absolute inset-y-0 right-0 flex items-center pr-3 text-text-muted transition-colors hover:text-text-main"
        @click="clear"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">close</span>
      </button>
    </div>
    <p v-if="error" :id="errorId" role="alert" class="text-xs text-red-500 flex items-center gap-1">
      <span aria-hidden="true" class="material-symbols-outlined text-[14px]">error</span>{{ error }}
    </p>
    <p v-if="hint && !error" :id="hintId" class="text-xs text-text-muted">{{ hint }}</p>
  </div>
</template>
