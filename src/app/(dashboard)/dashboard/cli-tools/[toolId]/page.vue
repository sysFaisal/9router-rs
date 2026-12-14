<!-- ponytail: port dari 9router cli-tools/[toolId]/page.js (notFound + machineId asal; di Vue guard "Tool not found" ada di ToolDetailClient). -->
<template>
  <ToolDetailClient :tool-id="toolId" />
</template>

<script setup>
import { computed } from "vue";
import { useRoute } from "vue-router";
import ToolDetailClient from "./ToolDetailClient.vue";

const route = useRoute();
const toolId = computed(() => route.params.toolId);
</script>
