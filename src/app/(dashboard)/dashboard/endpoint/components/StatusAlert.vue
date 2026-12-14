<!-- ponytail: port 1:1 dari 9router endpoint/components/StatusAlert.js. -->
<template>
  <div :class="['p-2 rounded text-sm', className, alertClass]">
    <template v-for="(part, i) in parts" :key="i">
      <a
        v-if="isUrl(part)"
        :href="part"
        target="_blank"
        rel="noreferrer"
        class="underline font-medium"
      >{{ part }}</a>
      <template v-else>{{ part }}</template>
    </template>
  </div>
</template>

<script setup>
import { computed } from "vue";

const props = defineProps({
  status: { type: Object, required: true },
  className: { type: String, default: "" },
});

const alertClass = computed(() => {
  if (props.status.type === "success") return "bg-green-500/10 text-green-600 dark:text-green-400";
  if (props.status.type === "warning") return "bg-yellow-500/10 text-yellow-600 dark:text-yellow-400";
  if (props.status.type === "info") return "bg-blue-500/10 text-blue-600 dark:text-blue-400";
  return "bg-red-500/10 text-red-600 dark:text-red-400";
});

const parts = computed(() => String(props.status.message || "").split(/(https?:\/\/[^\s]+)/g));
function isUrl(part) {
  return /^https?:\/\//.test(part);
}
</script>
