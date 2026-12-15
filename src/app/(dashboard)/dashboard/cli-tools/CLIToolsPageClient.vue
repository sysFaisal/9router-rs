<!-- ponytail: port 1:1 dari 9router CLIToolsPageClient.js. Status per tool dari GET /api/cli-tools/all-statuses nyata; gagal fetch tetap null ("Unknown", sama seperti render awal asal). -->
<script setup>
import { onMounted, ref } from "vue";
import { CLI_TOOLS, MITM_TOOLS } from "./cliToolsData.vue";
import ToolSummaryCard from "./components/ToolSummaryCard.vue";
import MitmLinkCard from "./components/MitmLinkCard.vue";
import Loading from "@/shared/components/Loading.vue";

const props = defineProps({
  machineId: { type: String, default: undefined },
});
void props;

const statuses = ref(null);
const loading = ref(true);
onMounted(async () => {
  try {
    const res = await fetch("/api/cli-tools/all-statuses", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (data && typeof data === "object") statuses.value = data;
  } catch { /* status tetap null (Unknown) */ }
  finally { loading.value = false; }
});

const regularTools = Object.entries(CLI_TOOLS);
const mitmTools = Object.entries(MITM_TOOLS);
</script>

<template>
  <div v-if="loading" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">
    <Loading v-for="i in 6" :key="i" type="card" />
  </div>
  <div v-else class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-1 sm:px-0">
    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3 sm:gap-4">
      <ToolSummaryCard
        v-for="[toolId, tool] in regularTools"
        :key="toolId"
        :tool-id="toolId"
        :tool="tool"
        :status="statuses?.[toolId] || null"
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
