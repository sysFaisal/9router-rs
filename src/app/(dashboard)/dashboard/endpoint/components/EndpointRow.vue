<!-- ponytail: port 1:1 dari 9router endpoint/components/EndpointRow.js. -->
<template>
  <div class="flex items-center gap-2">
    <span :class="['flex h-9 shrink-0 items-center text-xs font-mono min-w-[88px]', (props.badge === 'CF' || props.badge === 'TS') ? 'text-primary' : 'text-text-muted']">{{ props.label }}</span>
    <Input :model-value="props.url" readonly  :aria-label="`${props.label} endpoint URL`" class-name="flex-1 font-mono text-sm" input-class-name="h-9 py-0" />
    <button
      type="button"
       :aria-label="`Copy ${props.label} endpoint URL`"
      class="flex size-9 shrink-0 items-center justify-center rounded-lg text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
      @click="$emit('copy', props.url, props.copyId)"
    >
      <span aria-hidden="true" class="material-symbols-outlined text-[18px]">{{ props.copied === props.copyId ? "check" : "content_copy" }}</span>
    </button>
    <slot />
  </div>
</template>

<script setup>
import Input from "@/shared/components/Input.vue";

const props = defineProps({
  label: { type: String, required: true },
  url: { type: String, default: "" },
  copyId: { type: String, default: "" },
  copied: { type: [String, null], default: null },
  badge: { type: String, default: undefined },
});

defineEmits(["copy"]);
</script>
