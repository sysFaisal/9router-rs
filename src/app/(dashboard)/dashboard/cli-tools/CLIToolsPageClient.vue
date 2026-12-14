<!-- ponytail: port visual 1:1 dari 9router CLIToolsPageClient.js. Status per tool asal mem-fetch /api/cli-tools/all-statuses — di slice statis status null (label "Unknown" dari ToolSummaryCard, sama seperti render awal asal sebelum fetch selesai). CardSkeleton loading asal diganti grid kosongMap: daftar langsung dirender statis. -->
<script setup>
import { CLI_TOOLS, MITM_TOOLS } from "./cliToolsData.vue";
import ToolSummaryCard from "./components/ToolSummaryCard.vue";
import MitmLinkCard from "./components/MitmLinkCard.vue";

defineProps({
  machineId: { type: String, default: undefined },
});

const regularTools = Object.entries(CLI_TOOLS);
const mitmTools = Object.entries(MITM_TOOLS);
</script>

<template>
  <div class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-1 sm:px-0">
    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">
      <ToolSummaryCard
        v-for="[toolId, tool] in regularTools"
        :key="toolId"
        :tool-id="toolId"
        :tool="tool"
        :status="null"
      />
    </div>
    <div class="flex flex-col gap-3 sm:gap-4">
      <div class="flex items-center gap-2 px-1">
        <span class="material-symbols-outlined text-[18px] text-primary">security</span>
        <h2 class="text-sm font-semibold text-text-main">MITM Tools</h2>
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">
        <MitmLinkCard
          v-for="[toolId, tool] in mitmTools"
          :key="toolId"
          :tool="tool"
        />
      </div>
    </div>
  </div>
</template>
