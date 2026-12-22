<!-- ponytail: port dari 9router src/shared/components/RequestLogger.js. Log dari props logs (parent fetch nyata); toggle auto-refresh memicu `onRefresh` tiap 3s selama aktif. -->
<script setup>
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Toggle from "@/shared/components/Toggle.vue";

const props = defineProps({
  logs: { type: Array, default: undefined },
  loading: { type: Boolean, default: false },
  onRefresh: { type: Function, default: null },
});

// ponytail: log hanya dari props.logs (parent fetch nyata); tanpa props kosong.

const autoRefresh = ref(true);
let timer = null;

function stopTimer() {
  if (timer) {
    clearInterval(timer);
    timer = null;
  }
}
function startTimer() {
  stopTimer();
  if (!props.onRefresh) return;
  timer = setInterval(() => props.onRefresh(), 3000);
}
watch(autoRefresh, (on) => {
  if (on) {
    props.onRefresh?.();
    startTimer();
  } else {
    stopTimer();
  }
});
if (props.onRefresh) startTimer();
onBeforeUnmount(stopTimer);

const displayLogs = computed(() => (Array.isArray(props.logs) ? props.logs : []));
const isLoading = computed(() => !!props.loading);

function parseLog(log) {
  if (typeof log !== "string") return null;
  const parts = log.split(" | ");
  if (parts.length < 7) return null;
  return parts;
}
function statusClass(status) {
  if (status.includes("OK")) return "text-success";
  if (status.includes("FAILED")) return "text-error";
  return "text-primary animate-pulse";
}
const parsedLogs = computed(() => displayLogs.value.map(parseLog).filter(Boolean));
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex items-center justify-between">
      <h2 class="text-xl font-semibold">Request Logs</h2>
      <div class="flex items-center gap-2">
        <!-- ponytail: tanpa polling; toggle hanya state lokal, tidak memicu fetch. -->
        <Toggle v-model="autoRefresh" size="sm" label="Auto Refresh (3s)" />
      </div>
    </div>

    <Card class-name="overflow-hidden bg-surface-2">
      <div class="p-0 overflow-x-auto max-h-[600px] overflow-y-auto font-mono text-xs">
        <div v-if="isLoading && displayLogs.length === 0" class="p-8 text-center text-text-muted">Loading logs...</div>
        <div v-else-if="parsedLogs.length === 0" class="p-8 text-center text-text-muted">No logs recorded yet.</div>
        <table v-else class="w-full text-left border-collapse whitespace-nowrap">
          <thead class="sticky top-0 bg-surface-2 border-b border-border z-10">
            <tr>
              <th class="px-3 py-2 border-r border-border">DateTime</th>
              <th class="px-3 py-2 border-r border-border">Model</th>
              <th class="px-3 py-2 border-r border-border">Provider</th>
              <th class="px-3 py-2 border-r border-border">Account</th>
              <th class="px-3 py-2 border-r border-border">In</th>
              <th class="px-3 py-2 border-r border-border">Out</th>
              <th class="px-3 py-2">Status</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border/50">
            <tr
              v-for="(parts, i) in parsedLogs"
              :key="i"
              :class="`hover:bg-primary/5 transition-colors ${parts[6].includes('PENDING') ? 'bg-primary/5' : ''}`"
            >
              <td class="px-3 py-1.5 border-r border-border text-text-muted">{{ parts[0] }}</td>
              <td class="px-3 py-1.5 border-r border-border font-medium">{{ parts[1] }}</td>
              <td class="px-3 py-1.5 border-r border-border">
                <span class="px-1.5 py-0.5 rounded bg-surface-2 border border-border text-[10px] uppercase font-bold">{{ parts[2] }}</span>
              </td>
              <td class="px-3 py-1.5 border-r border-border truncate max-w-[150px]" :title="parts[3]">{{ parts[3] }}</td>
              <td class="px-3 py-1.5 border-r border-border text-right text-primary">{{ parts[4] }}</td>
              <td class="px-3 py-1.5 border-r border-border text-right text-success">{{ parts[5] }}</td>
              <td :class="`px-3 py-1.5 font-bold ${statusClass(parts[6])}`">{{ parts[6] }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </Card>
    <div class="text-[10px] text-text-muted italic">
      Logs are loaded from the request history database.
    </div>
  </div>
</template>
