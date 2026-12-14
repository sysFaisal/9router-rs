<!-- ponytail: SSE nyata dari GET /api/translator/console-logs/stream (init/lines/clear) via fetch+ReadableStream; Clear memanggil DELETE /api/translator/console-logs nyata lalu mengosongkan tampilan lokal (pola Leptos console_log.rs). -->
<script setup>
import { onMounted, onUnmounted, ref } from "vue";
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

const logs = ref([]);
const connected = ref(false);
const clearing = ref(false);
let abortController = null;

async function handleClear() {
  if (clearing.value) return;
  clearing.value = true;
  try {
    await fetch("/api/translator/console-logs", { method: "DELETE", credentials: "same-origin" });
  } catch { /* tampilan lokal tetap dikosongkan, mengikuti Leptos */ }
  logs.value = [];
  clearing.value = false;
}

onMounted(async () => {
  abortController = new AbortController();
  try {
    const res = await fetch("/api/translator/console-logs/stream", {
      credentials: "same-origin",
      signal: abortController.signal,
    });
    if (!res.ok || !res.body) throw new Error(`stream ${res.status}`);
    connected.value = true;
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      let idx;
      while ((idx = buffer.indexOf("\n\n")) !== -1) {
        const block = buffer.slice(0, idx + 2);
        buffer = buffer.slice(idx + 2);
        for (const rawLine of block.trimEnd().split("\n")) {
          const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
          if (!line.startsWith("data:")) continue;
          let v;
          try { v = JSON.parse(line.slice(5).trimStart()); } catch { continue; }
          if (v.type === "init" && Array.isArray(v.logs)) logs.value = [...logs.value, ...v.logs.filter((x) => typeof x === "string")];
          else if (v.type === "lines" && Array.isArray(v.lines)) logs.value = [...logs.value, ...v.lines.filter((x) => typeof x === "string")];
          else if (v.type === "clear") logs.value = [];
        }
      }
    }
  } catch { /* gagal stream -> keadaan awal kosong, mengikuti Leptos */ }
  connected.value = false;
});

onUnmounted(() => abortController?.abort());
</script>

<template>
<div class="">
  <Card>
    <div class="flex items-center justify-end px-4 pt-3 pb-2">
      <Button size="sm" variant="outline" icon="delete" :disabled="clearing" @click="handleClear">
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
