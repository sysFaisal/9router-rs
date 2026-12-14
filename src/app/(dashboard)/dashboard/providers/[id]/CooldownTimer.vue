<!-- ponytail: port 1:1 dari 9router providers/[id]/CooldownTimer.js -->
<script setup>
import { onBeforeUnmount, onMounted, ref, watch } from "vue";

const props = defineProps({ until: { type: String, required: true } });
const remaining = ref("");
let timer = null;

function update() {
  const diff = new Date(props.until).getTime() - Date.now();
  if (diff <= 0) { remaining.value = ""; return; }
  const secs = Math.floor(diff / 1000);
  if (secs < 60) remaining.value = `${secs}s`;
  else if (secs < 3600) remaining.value = `${Math.floor(secs / 60)}m ${secs % 60}s`;
  else remaining.value = `${Math.floor(secs / 3600)}h ${Math.floor((secs % 3600) / 60)}m`;
}

onMounted(() => { update(); timer = setInterval(update, 1000); });
onBeforeUnmount(() => clearInterval(timer));
watch(() => props.until, update);
</script>

<template>
  <span v-if="remaining" class="text-xs text-orange-500 font-mono">⏱ {{ remaining }}</span>
</template>
