<!-- ponytail: port 1:1 dari 9router src/shared/components/NoAuthProxyCard.js. Data pool/strategi dari props pemanggil (providerId dipertahankan utk parity API asal); save asal fetch /api/settings -> no-op lokal berponytail. -->
<script setup>
import { computed, ref, watch } from "vue";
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

const saving = ref(false);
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

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProxyPools = [];

// ponytail: save asal fetch /api/settings -> no-op lokal; tanpa jaringan, tanpa toast sukses palsu. Perubahan hanya emit ke pemanggil (update:proxyPoolId/update:rotateStrategy/change) dan flash lokal.
function save(poolId, strategy) {
  emit("update:proxyPoolId", poolId);
  emit("update:rotateStrategy", strategy);
  emit("change", { providerId: props.providerId, proxyPoolId: poolId, rotateStrategy: strategy });
  // ponytail: tanpa save jaringan, flash "Saved" asal tidak ditampilkan (tanpa sukses palsu).
  savedFlash.value = false;
  if (savedTimer) clearTimeout(savedTimer);
}

function handlePoolChange(newPoolId) {
  localProxyPoolId.value = newPoolId;
  save(newPoolId, localRotateStrategy.value);
}

function handleStrategyChange(newStrategy) {
  localRotateStrategy.value = newStrategy;
  save(localProxyPoolId.value, newStrategy);
}

const canRotate = computed(() => (props.proxyPools?.length || 0) >= 2 || previewProxyPools.length >= 2);
const isRotation = computed(() => localRotateStrategy.value !== "none");

const poolOptions = computed(() => {
  const pools = (props.proxyPools && props.proxyPools.length ? props.proxyPools : previewProxyPools) || [];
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
          Rotating through all {{ (props.proxyPools?.length || previewProxyPools.length || 0) }} active pools in order. State is in-memory (resets on restart).
        </template>
        <template v-else-if="isRotation">
          Picking a random pool from {{ (props.proxyPools?.length || previewProxyPools.length || 0) }} active pools each request.
        </template>
        <template v-else>Uses the selected pool above. Set to Round-robin or Random to rotate across all active pools.</template>
      </p>
    </div>
  </Card>
</template>
