<!-- ponytail: port 1:1 dari 9router providers/components/ModelAvailabilityBadge.js. Status kini dari GET /api/models/availability nyata (polling lokal dipertahankan); Clear cooldown nyata POST /api/models/availability {action:clearCooldown}. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Button from "@/shared/components/Button.vue";

const STATUS_CONFIG_LOCAL = {
  available: { icon: "check_circle", color: "var(--color-success)", label: "Available" },
  cooldown: { icon: "schedule", color: "var(--color-warning)", label: "Cooldown" },
  unavailable: { icon: "error", color: "var(--color-danger)", label: "Unavailable" },
  unknown: { icon: "help", color: "var(--color-text-muted)", label: "Unknown" },
};

// ponytail: status hanya dari GET /api/models/availability nyata; kosong sampai fetch pertama. Target: 0.
const liveData = ref(null);
const expanded = ref(false);
const wrapperRef = ref(null);
const triggerRef = ref(null);

const models = computed(() => (liveData.value && Array.isArray(liveData.value.models) ? liveData.value.models : []));
const loadError = ref("");
const unavailableCount = computed(
  () => liveData.value?.unavailableCount ?? models.value.filter((m) => m.status !== "available").length,
);
const isHealthy = computed(() => unavailableCount.value === 0);
const byProvider = computed(() => {
  const grouped = {};
  for (const m of models.value) {
    if (m.status === "available") continue;
    const key = m.provider || "unknown";
    if (!grouped[key]) grouped[key] = [];
    grouped[key].push(m);
  }
  return grouped;
});

function onDocMouseDown(e) {
  if (wrapperRef.value && !wrapperRef.value.contains(e.target)) expanded.value = false;
}
function onKeydown(e) {
  if (e.key !== "Escape") return;
  expanded.value = false;
  triggerRef.value?.focus();
}
let pollTimer = null;
async function fetchStatus() {
  loadError.value = "";
  try {
    const res = await fetch("/api/models/availability", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.models)) throw new Error("Invalid availability response");
    liveData.value = data;
  } catch (e) {
    liveData.value = null;
    loadError.value = e?.message || "Failed to load model status";
    // polling terjadwal tetap berjalan untuk pemulihan.
  }
}
async function handleClearCooldown(m) {
  try {
    const res = await fetch("/api/models/availability", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ action: "clearCooldown", provider: m.provider, model: m.model }) });
    if (res.ok) await fetchStatus();
  } catch { /* ponytail: gagal diam-diam seperti asal (notify error saja) */ }
}
onMounted(() => {
  document.addEventListener("mousedown", onDocMouseDown);
  document.addEventListener("keydown", onKeydown);
  fetchStatus();
  pollTimer = setInterval(fetchStatus, 30000);
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDocMouseDown);
  document.removeEventListener("keydown", onKeydown);
  if (pollTimer) clearInterval(pollTimer);
});


</script>

<template>
  <div ref="wrapperRef" class="relative">
    <button
      ref="triggerRef"
      type="button"
      :aria-expanded="expanded"
      aria-haspopup="dialog"
      aria-controls="model-status-popover"
      :class="`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium border transition-colors ${isHealthy ? 'bg-emerald-500/10 border-emerald-500/20 text-emerald-700 dark:text-emerald-400 hover:bg-emerald-500/15' : 'bg-amber-500/10 border-amber-500/20 text-amber-700 dark:text-amber-400 hover:bg-amber-500/15'}`"
      @click="expanded = !expanded"
    >
      <span aria-hidden="true" class="material-symbols-outlined text-[14px]">
        {{ isHealthy ? "verified" : "warning" }}
      </span>
      {{ isHealthy ? "All models operational" : `${unavailableCount} model${unavailableCount !== 1 ? "s" : ""} with issues` }}
    </button>

    <div
      v-if="expanded"
      id="model-status-popover"
      role="dialog"
      aria-label="Model status"
      class="absolute top-full right-0 mt-2 w-80 lg-menu rounded-[16px] lg-materialize z-50 overflow-hidden"
    >
      <div class="flex items-center justify-between px-4 py-3 border-b border-border bg-bg">
        <div class="flex items-center gap-2">
          <span
            class="material-symbols-outlined text-[16px]"
            :style="{ color: isHealthy ? 'var(--color-success)' : 'var(--color-warning)' }"
          >{{ isHealthy ? "verified" : "warning" }}</span>
          <span class="text-sm font-semibold text-text-main">Model Status</span>
        </div>
        <!-- ponytail: Refresh nyata memanggil fetchStatus (GET /api/models/availability). -->
        <button
          type="button"
          aria-label="Refresh model status"
          class="p-1.5 rounded-lg hover:bg-surface text-text-muted hover:text-text-main transition-colors"
          @click="fetchStatus"
        >
          <span aria-hidden="true" class="material-symbols-outlined text-[14px]">refresh</span>
        </button>
      </div>

      <div class="px-4 py-3 max-h-60 overflow-y-auto">
        <p v-if="loadError" role="alert" class="text-sm text-red-500 text-center py-2">{{ loadError }}</p>
        <p v-else-if="isHealthy" class="text-sm text-text-muted text-center py-2">
          All models are responding normally.
        </p>
        <div v-else class="flex flex-col gap-2.5">
          <div v-for="(provModels, provider) in byProvider" :key="provider">
            <p class="text-xs font-semibold text-text-main mb-1.5 capitalize">{{ provider }}</p>
            <div class="flex flex-col gap-1">
              <div
                v-for="m in provModels"
                :key="`${m.provider}-${m.model}`"
                class="flex items-center justify-between px-2.5 py-1.5 rounded-lg bg-surface/30"
              >
                <div class="flex items-center gap-1.5 min-w-0">
                  <span
                    class="material-symbols-outlined text-[14px] shrink-0"
                    :style="{ color: (STATUS_CONFIG_LOCAL[m.status] || STATUS_CONFIG_LOCAL.unknown).color }"
                  >{{ (STATUS_CONFIG_LOCAL[m.status] || STATUS_CONFIG_LOCAL.unknown).icon }}</span>
                  <span class="font-mono text-xs text-text-main truncate">{{ m.model }}</span>
                </div>
                <!-- ponytail: Clear cooldown nyata POST /api/models/availability (handleClearCooldown). -->
                <Button v-if="m.status === 'cooldown'" size="sm" variant="ghost" class-name="text-[10px] px-1.5! py-0.5! ml-2" @click="handleClearCooldown(m)">
                  Clear
                </Button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
