<!-- ponytail: port 1:1 dari 9router endpoint/components/SecurityWarning.js. -->
<template>
  <div class="flex items-center gap-2 px-3 py-2 rounded-lg bg-amber-500/10 border border-amber-500/20 text-amber-600 dark:text-amber-400">
    <span class="material-symbols-outlined text-[16px] shrink-0 mt-0.5">warning</span>
    <p class="text-xs flex-1">{{ message }}</p>
    <a
      v-if="action"
      :href="action.href"
      class="text-xs font-medium underline shrink-0 hover:opacity-80"
      @click="onActionClick"
    >{{ action.label }}</a>
  </div>
</template>

<script setup>
const props = defineProps({
  message: { type: String, required: true },
  action: { type: Object, default: null },
});

function onActionClick(event) {
  if (props.action?.href?.startsWith("#")) {
    event.preventDefault();
    document.getElementById(props.action.href.slice(1))?.scrollIntoView({ behavior: "smooth" });
  }
}
</script>
