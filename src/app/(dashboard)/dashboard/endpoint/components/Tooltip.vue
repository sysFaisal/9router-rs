<!-- ponytail: port 1:1 dari 9router endpoint/components/Tooltip.js (tooltip inline gaya Claude Code CLI). -->
<template>
  <span
    tabindex="0"
    role="img"
    :aria-label="props.text"
    class="relative group inline-flex items-center rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40"
  >
    <span aria-hidden="true" class="material-symbols-outlined text-[14px] text-text-muted cursor-help">help</span>
    <span class="pointer-events-none absolute left-5 top-1/2 -translate-y-1/2 z-50 w-64 rounded-[10px] border border-white/15 bg-neutral-900/90 px-2.5 py-1.5 text-xs text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100 shadow-lg">
      {{ props.text }}
    </span>
  </span>
</template>

<script setup>
const props = defineProps({ text: { type: String, required: true } });
</script>
