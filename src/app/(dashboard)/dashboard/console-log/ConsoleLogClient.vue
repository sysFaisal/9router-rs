<!-- ponytail: port visual 1:1 dari 9router console-log/ConsoleLogClient.js. Stream asal (/api/translator/console-logs/stream) dan tombol Clear asal (DELETE /api/translator/console-logs) dibuat inert di slice statis: tidak ada koneksi, tidak ada polling, logs tetap [] sehingga keadaan awal tampil "No console logs yet." persis asal; Clear disabled/no-op tanpa sukses palsu. -->
<script setup>
import { ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";

const LOG_LEVEL_COLORS = {
  LOG: "text-green-600 dark:text-green-400",
  INFO: "text-blue-700 dark:text-blue-400",
  WARN: "text-amber-700 dark:text-amber-400",
  ERROR: "text-red-700 dark:text-red-400",
  DEBUG: "text-purple-700 dark:text-purple-400",
};

function colorForLine(line) {
  const match = (line || "").match(/\[(\w+)\]/g);
  const levelTag = match ? match[1]?.replace(/\[|\]/g, "") : null;
  return LOG_LEVEL_COLORS[levelTag] || "text-green-600 dark:text-green-400";
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewLogs = [];

const logs = ref([...previewLogs]);
const connected = ref(false);
</script>

<template>
<div class="">
  <Card>
    <div class="flex items-center justify-end px-4 pt-3 pb-2">
      <!-- ponytail: Clear asal memanggil DELETE /api/translator/console-logs — disabled/no-op di slice statis, tanpa sukses palsu. -->
      <Button size="sm" variant="outline" icon="delete" disabled>
        Clear
      </Button>
    </div>
    <div
      role="log"
      aria-live="polite"
      class="bg-surface-2 rounded-b-[14px] p-4 text-xs font-mono h-[calc(100dvh-14rem)] min-h-[280px] overflow-y-auto"
    >
      <span v-if="logs.length === 0" class="text-text-muted">No console logs yet.</span>
      <div v-else class="space-y-0.5">
        <div v-for="(line, i) in logs" :key="i"><span :class="colorForLine(line)">{{ line }}</span></div>
      </div>
    </div>
  </Card>
</div>
</template>
