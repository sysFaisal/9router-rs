<!-- ponytail: port 1:1 dari 9router src/shared/components/NoAuthProxyCard.js. Load GET /api/proxy-pools?isActive=true + GET /api/settings saat mount; Save PATCH /api/settings (providerStrategies). Prop proxyPools pemanggil (providers/[id]) tetap dihormati bila diberikan. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Badge from "@/shared/components/Badge.vue";
import Select from "@/shared/components/Select.vue";

const NONE_PROXY_POOL_VALUE = "__none__";
const STRATEGIES = [
  { value: "none", label: "None (single pool)" },
  { value: "round-robin", label: "Round-robin" },
  { value: "random", label: "Random" },
];

const props = defineProps({
  providerId: { type: String, required: true },
  proxyPools: { type: Array, default: () => [] },
  proxyPoolId: { type: String, default: NONE_PROXY_POOL_VALUE },
  rotateStrategy: { type: String, default: "none" },
});

const emit = defineEmits(["update:proxyPoolId", "update:rotateStrategy", "change"]);

const fetchedPools = ref([]);
const saving = ref(false);
const saveError = ref("");
const savedFlash = ref(false);
const localProxyPoolId = ref(props.proxyPoolId);
const localRotateStrategy = ref(props.rotateStrategy);
let savedTimer = null;

watch(
  () => props.proxyPoolId,
  (value) => {
    localProxyPoolId.value = value;
  },
);
watch(
  () => props.rotateStrategy,
  (value) => {
    localRotateStrategy.value = value;
  },
);

onMounted(async () => {
  try {
    const [poolRes, settingsRes] = await Promise.all([
      fetch("/api/proxy-pools?isActive=true", { cache: "no-store", credentials: "same-origin" }),
      fetch("/api/settings", { cache: "no-store", credentials: "same-origin" }),
    ]);
    const poolData = poolRes.ok ? await poolRes.json().catch(() => ({})) : { proxyPools: [] };
    fetchedPools.value = Array.isArray(poolData.proxyPools) ? poolData.proxyPools : [];
    const settingsData = settingsRes.ok ? await settingsRes.json().catch(() => ({})) : {};
    const override = (settingsData.providerStrategies || {})[props.providerId] || {};
    localProxyPoolId.value = override.proxyPoolId || props.proxyPoolId || NONE_PROXY_POOL_VALUE;
    localRotateStrategy.value = override.rotateStrategy || props.rotateStrategy || "none";
  } catch { /* biarkan state props tampil; error save akan muncul saat disimpan */ }
});

async function save(poolId, strategy) {
  saving.value = true;
  saveError.value = "";
  try {
    const res = await fetch("/api/settings", { cache: "no-store", credentials: "same-origin" });
    const data = res.ok ? await res.json().catch(() => ({})) : {};
    const current = data.providerStrategies || {};
    const override = { ...(current[props.providerId] || {}) };
    if (poolId === NONE_PROXY_POOL_VALUE) delete override.proxyPoolId;
    else override.proxyPoolId = poolId;
    if (strategy === "none") delete override.rotateStrategy;
    else override.rotateStrategy = strategy;
    const updated = { ...current };
    if (Object.keys(override).length === 0) delete updated[props.providerId];
    else updated[props.providerId] = override;
    const patchRes = await fetch("/api/settings", { method: "PATCH", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerStrategies: updated }) });
    if (!patchRes.ok) {
      const errData = await patchRes.json().catch(() => ({}));
      throw new Error(errData?.error || `HTTP ${patchRes.status}`);
    }
    emit("update:proxyPoolId", poolId);
    emit("update:rotateStrategy", strategy);
    emit("change", { providerId: props.providerId, proxyPoolId: poolId, rotateStrategy: strategy });
    savedFlash.value = true;
    if (savedTimer) clearTimeout(savedTimer);
    savedTimer = setTimeout(() => { savedFlash.value = false; }, 1500);
  } catch (e) {
    saveError.value = e?.message || "Failed to save proxy config";
    localProxyPoolId.value = props.proxyPoolId || NONE_PROXY_POOL_VALUE;
    localRotateStrategy.value = props.rotateStrategy || "none";
  } finally {
    saving.value = false;
  }
}

function handlePoolChange(newPoolId) {
  localProxyPoolId.value = newPoolId;
  save(newPoolId, localRotateStrategy.value);
}

function handleStrategyChange(newStrategy) {
  localRotateStrategy.value = newStrategy;
  save(localProxyPoolId.value, newStrategy);
}

const effectivePools = computed(() => (props.proxyPools && props.proxyPools.length ? props.proxyPools : fetchedPools.value));
const canRotate = computed(() => (effectivePools.value?.length || 0) >= 2 );
const isRotation = computed(() => localRotateStrategy.value !== "none");

const poolOptions = computed(() => {
  const pools = (effectivePools.value && effectivePools.value.length ? effectivePools.value : []) || [];
  return [
    { value: NONE_PROXY_POOL_VALUE, label: "None (direct)" },
    ...pools.map((pool) => ({ value: pool.id, label: pool.name })),
  ];
});
</script>

<template>
  <Card>
    <div class="flex items-center gap-3 mb-4">
      <div class="inline-flex items-center justify-center w-10 h-10 rounded-full bg-green-500/10 text-green-500">
        <span class="material-symbols-outlined text-[20px]">lock_open</span>
      </div>
      <div class="flex-1">
        <p class="text-sm font-medium">No authentication required</p>
        <p class="text-xs text-text-muted">This provider is ready to use. Optionally route requests through a proxy pool to bypass IP-based limits.</p>
      </div>
      <Badge v-if="savedFlash" variant="success" size="sm">Saved</Badge>
    </div>

    <Select
      label="Proxy Pool"
      :value="localProxyPoolId"
      :options="poolOptions"
      :disabled="saving || isRotation"
      :hint="isRotation ? 'Pool selector is ignored when rotation is active — all active pools are used.' : undefined"
      @change="handlePoolChange"
    />

    <div class="flex flex-col gap-2 mt-4">
      <label class="text-sm font-medium text-text-main">Rotation Strategy</label>
      <select
        :value="localRotateStrategy"
        class="py-2 px-3 text-sm text-text-main bg-white dark:bg-white/5 border border-black/10 dark:border-white/10 rounded-md focus:ring-1 focus:ring-primary/30 focus:border-primary/50 focus:outline-none transition-all disabled:opacity-50"
        :disabled="saving"
        @change="handleStrategyChange($event.target.value)"
      >
        <option v-for="strategy in STRATEGIES" :key="strategy.value" :value="strategy.value" :disabled="strategy.value !== 'none' && !canRotate">
          {{ strategy.label }}
        </option>
      </select>
      <p class="text-xs text-text-muted">
        <template v-if="!canRotate">Need at least 2 active proxy pools for rotation.</template>
        <template v-else-if="isRotation && localRotateStrategy === 'round-robin'">
          Rotating through all {{ (effectivePools?.length || 0) }} active pools in order. State is in-memory (resets on restart).
        </template>
        <template v-else-if="isRotation">
          Picking a random pool from {{ (effectivePools?.length || 0) }} active pools each request.
        </template>
        <template v-else>Uses the selected pool above. Set to Round-robin or Random to rotate across all active pools.</template>
      </p>
      <p v-if="saveError" class="text-xs text-red-500">{{ saveError }}</p>
    </div>
  </Card>
</template>
