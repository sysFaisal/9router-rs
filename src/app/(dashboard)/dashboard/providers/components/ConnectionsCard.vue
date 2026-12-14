<!-- ponytail: port 1:1 dari 9router providers/components/ConnectionsCard.js (+ CooldownTimer/ConnectionRow/AddApiKeyModal inline asal). Fetch connections/proxy/settings asal diganti preview lokal; swap/toggle/proxy/delete/save/strategy asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada sukses palsu). EditConnectionModal shared belum terport Vue -> modal edit lokal setara di file ini. Select shared belum terport Vue -> <select> lokal setara. -->
<script setup>
import { computed, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";
import WebLoginButton from "./WebLoginButton.vue";
import CooldownTimer from "../[id]/CooldownTimer.vue";

const props = defineProps({
  providerId: { type: String, required: true },
  isOAuth: { type: Boolean, default: false },
  loginProviderId: { type: String, default: null },
});

// ponytail: getStatusVariant dari shared util connectionStatus asal; logika lokal setara.
function getConnectionStatusVariant(isActive, effectiveStatus) {
  if (isActive === false) return "default";
  if (effectiveStatus === "active" || effectiveStatus === "success") return "success";
  if (effectiveStatus === "error" || effectiveStatus === "expired" || effectiveStatus === "unavailable") return "error";
  return "default";
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProxyPools = [
  { id: "pool-1", name: "Default Pool", proxyUrl: "http://127.0.0.1:7890", noProxy: "localhost,127.0.0.1", isActive: true },
];
const previewConnections = [
  {
    id: "conn-1",
    name: props.isOAuth ? "work@example.com" : "Production Key",
    email: props.isOAuth ? "work@example.com" : undefined,
    testStatus: "active",
    isActive: true,
    priority: 1,
    providerSpecificData: { proxyPoolId: "pool-1" },
  },
  {
    id: "conn-2",
    name: props.isOAuth ? "personal@example.com" : "Dev Key",
    email: props.isOAuth ? "personal@example.com" : undefined,
    testStatus: "active",
    isActive: true,
    priority: 2,
    providerSpecificData: {},
  },
];

const connections = ref([...previewConnections]);
const proxyPools = ref([...previewProxyPools]);
const showAddModal = ref(false);
const showEditModal = ref(false);
const selectedConnection = ref(null);
const providerStrategy = ref(null);
const providerStickyLimit = ref("1");
const confirmState = ref(null);

const addForm = ref({ name: "", apiKey: "", priority: 1, proxyPoolId: "__none__" });
const editForm = ref({ name: "", apiKey: "", priority: 1, proxyPoolId: "__none__" });

function swapPriority(i1, i2) {
  if (i2 < 0 || i2 >= connections.value.length) return;
  const next = [...connections.value];
  [next[i1], next[i2]] = [next[i2], next[i1]];
  connections.value = next.map((c, idx) => ({ ...c, priority: idx + 1 }));
}
function toggleActive(id, isActive) {
  connections.value = connections.value.map((c) => (c.id === id ? { ...c, isActive } : c));
}
function updateProxy(id, proxyPoolId) {
  connections.value = connections.value.map((c) =>
    c.id === id ? { ...c, providerSpecificData: { ...c.providerSpecificData, proxyPoolId } } : c,
  );
}
function openEdit(conn) {
  selectedConnection.value = conn;
  editForm.value = {
    name: conn.name || "",
    apiKey: "",
    priority: conn.priority || 1,
    proxyPoolId: conn.providerSpecificData?.proxyPoolId || "__none__",
  };
  showEditModal.value = true;
}
// ponytail: delete/save/strategy asal memanggil API -> lokal no-op visual (confirm tetap tampil, tidak ada fetch).
function handleDelete(id) {
  confirmState.value = {
    title: "Delete Connection",
    message: "Delete this connection?",
    onConfirm: () => {
      confirmState.value = null;
      connections.value = connections.value.filter((c) => c.id !== id);
    },
  };
}
function onRoundRobinToggle(enabled) {
  providerStrategy.value = enabled ? "round-robin" : null;
  if (enabled && !providerStickyLimit.value) providerStickyLimit.value = "1";
}
function statusVariant(conn) {
  return getConnectionStatusVariant(conn.isActive, conn.testStatus);
}
const hasProxyPools = computed(() => proxyPools.value.length > 0);
void hasProxyPools;
</script>

<template>
  <Card>
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-4">
      <h2 class="text-lg font-semibold">Connections</h2>
      <div class="flex flex-wrap items-center gap-2">
        <span class="text-xs text-text-muted font-medium">Round Robin</span>
        <Toggle
          :checked="providerStrategy === 'round-robin'"
          @change="onRoundRobinToggle"
        />
        <div v-if="providerStrategy === 'round-robin'" class="flex flex-wrap items-center gap-1.5">
          <span class="text-xs text-text-muted">Sticky:</span>
          <input
            type="number"
            min="1"
            :value="providerStickyLimit"
            class="w-16 px-2 py-1 text-xs border border-border rounded-md bg-background focus:outline-none focus:border-primary"
            @input="providerStickyLimit = $event.target.value"
          />
        </div>
      </div>
    </div>

    <div v-if="connections.length === 0" class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <p class="text-sm text-text-muted">No connections yet</p>
      <div class="flex flex-wrap gap-2">
        <WebLoginButton v-if="loginProviderId" :provider-id="loginProviderId" />
        <Button size="sm" icon="add" @click="showAddModal = true">Add Connection</Button>
      </div>
    </div>
    <template v-else>
      <div class="flex flex-col divide-y divide-black/[0.03] dark:divide-white/[0.03] max-h-[500px] overflow-y-auto pr-1">
        <div
          v-for="(conn, idx) in connections"
          :key="conn.id"
          :class="`group flex flex-col gap-3 p-2 rounded-lg sm:flex-row sm:items-center sm:justify-between hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors ${conn.isActive === false ? 'opacity-60' : ''}`"
        >
          <div class="flex w-full min-w-0 flex-1 items-start gap-3 sm:items-center">
            <div class="flex flex-col">
              <button
                type="button"
                :disabled="idx === 0"
                :class="`p-0.5 rounded ${idx === 0 ? 'text-text-muted/30 cursor-not-allowed' : 'hover:bg-sidebar text-text-muted hover:text-primary'}`"
                @click="swapPriority(idx, idx - 1)"
              >
                <span class="material-symbols-outlined text-sm">keyboard_arrow_up</span>
              </button>
              <button
                type="button"
                :disabled="idx === connections.length - 1"
                :class="`p-0.5 rounded ${idx === connections.length - 1 ? 'text-text-muted/30 cursor-not-allowed' : 'hover:bg-sidebar text-text-muted hover:text-primary'}`"
                @click="swapPriority(idx, idx + 1)"
              >
                <span class="material-symbols-outlined text-sm">keyboard_arrow_down</span>
              </button>
            </div>
            <span class="material-symbols-outlined text-base text-text-muted">{{ isOAuth ? "lock" : "key" }}</span>
            <div class="flex-1 min-w-0">
              <p class="text-sm font-medium truncate">{{ conn.name || conn.email || "OAuth Account" }}</p>
              <div class="flex flex-wrap items-center gap-2 mt-1">
                <Badge :variant="statusVariant(conn)" size="sm" dot>
                  {{ conn.isActive === false ? "disabled" : conn.testStatus || "Unknown" }}
                </Badge>
                <Badge v-if="conn.providerSpecificData?.proxyPoolId" variant="success" size="sm">Proxy</Badge>
                <CooldownTimer v-if="conn.modelLockUntil" :until="conn.modelLockUntil" />
                <span v-if="conn.lastError && conn.isActive !== false" class="text-xs text-red-500 truncate max-w-[300px]" :title="conn.lastError">{{ conn.lastError }}</span>
                <span class="text-xs text-text-muted">#{{ conn.priority }}</span>
              </div>
              <div v-if="conn.providerSpecificData?.proxyPoolId" class="mt-1 flex flex-wrap items-center gap-2">
                <span class="text-[11px] text-text-muted truncate max-w-[420px]">Pool: {{ proxyPools.find((p) => p.id === conn.providerSpecificData.proxyPoolId)?.name || conn.providerSpecificData.proxyPoolId }}</span>
              </div>
            </div>
          </div>
          <div class="flex w-full flex-wrap items-center justify-between gap-2 sm:w-auto sm:justify-end">
            <div class="flex flex-wrap gap-1">
              <!-- ponytail: proxy update asal memanggil API; preview lokal hanya mengubah state baris ini. -->
              <button
                v-if="hasProxyPools"
                type="button"
                class="flex flex-col items-center px-2 py-1 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary"
                @click="updateProxy(conn.id, conn.providerSpecificData?.proxyPoolId ? null : proxyPools[0].id)"
              >
                <span class="material-symbols-outlined text-[18px]">lan</span>
                <span class="text-[10px] leading-tight">Proxy</span>
              </button>
              <button type="button" class="flex flex-col items-center px-2 py-1 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary" @click="openEdit(conn)">
                <span class="material-symbols-outlined text-[18px]">edit</span>
                <span class="text-[10px] leading-tight">Edit</span>
              </button>
              <button type="button" class="flex flex-col items-center px-2 py-1 rounded hover:bg-red-500/10 text-red-500" @click="handleDelete(conn.id)">
                <span class="material-symbols-outlined text-[18px]">delete</span>
                <span class="text-[10px] leading-tight">Delete</span>
              </button>
            </div>
            <Toggle size="sm" :checked="conn.isActive ?? true" :title="(conn.isActive ?? true) ? 'Disable' : 'Enable'" @change="toggleActive(conn.id, $event)" />
          </div>
        </div>
      </div>
      <div class="mt-4 flex justify-stretch gap-2 sm:justify-start">
        <Button size="sm" icon="add" @click="showAddModal = true">Add</Button>
        <WebLoginButton v-if="loginProviderId" :provider-id="loginProviderId" />
      </div>
    </template>
  </Card>

  <!-- AddApiKeyModal inline asal (versi komponen) -->
  <Modal :is-open="showAddModal" :title="`Add ${providerId} API Key`" @close="showAddModal = false">
    <div class="flex flex-col gap-4">
      <Input label="Name" :model-value="addForm.name" placeholder="Production Key" @update:model-value="addForm.name = $event" />
      <div class="flex gap-2">
        <Input label="API Key" type="password" :model-value="addForm.apiKey" class-name="flex-1" @update:model-value="addForm.apiKey = $event" />
        <div class="pt-6">
          <!-- ponytail: Check/Save asal memanggil API; static preview -> disabled no-op. -->
          <Button variant="secondary" disabled>Check</Button>
        </div>
      </div>
      <Input label="Priority" type="number" :model-value="addForm.priority" @update:model-value="addForm.priority = Number.parseInt($event) || 1" />
      <div class="flex flex-col gap-1.5">
        <label for="connections-card-add-proxy" class="text-sm font-medium text-text-main">Proxy Pool</label>
        <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
        <select
          id="connections-card-add-proxy"
          :value="addForm.proxyPoolId"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="addForm.proxyPoolId = $event.target.value"
        >
          <option value="__none__">None</option>
          <option v-for="pool in proxyPools" :key="pool.id" :value="pool.id">{{ pool.name }}</option>
        </select>
      </div>
      <div class="flex gap-2">
        <Button full-width disabled>Save</Button>
        <Button variant="ghost" full-width @click="showAddModal = false">Cancel</Button>
      </div>
    </div>
  </Modal>

  <!-- ponytail: EditConnectionModal shared belum terport Vue — modal edit lokal setara di file ini. -->
  <Modal :is-open="showEditModal" title="Edit Connection" @close="showEditModal = false">
    <div class="flex flex-col gap-4">
      <Input label="Name" :model-value="editForm.name" @update:model-value="editForm.name = $event" />
      <Input label="API Key" type="password" :model-value="editForm.apiKey" @update:model-value="editForm.apiKey = $event" />
      <Input label="Priority" type="number" :model-value="editForm.priority" @update:model-value="editForm.priority = Number.parseInt($event) || 1" />
      <div class="flex flex-col gap-1.5">
        <label for="connections-card-edit-proxy" class="text-sm font-medium text-text-main">Proxy Pool</label>
        <select
          id="connections-card-edit-proxy"
          :value="editForm.proxyPoolId"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="editForm.proxyPoolId = $event.target.value"
        >
          <option value="__none__">None</option>
          <option v-for="pool in proxyPools" :key="pool.id" :value="pool.id">{{ pool.name }}</option>
        </select>
      </div>
      <div class="flex gap-2">
        <!-- ponytail: Save asal memperbarui connection via API; static preview -> disabled no-op. -->
        <Button full-width disabled>Save</Button>
        <Button variant="ghost" full-width @click="showEditModal = false">Cancel</Button>
      </div>
    </div>
  </Modal>

  <ConfirmModal
    :is-open="!!confirmState"
    :title="confirmState?.title || 'Confirm'"
    :message="confirmState?.message"
    variant="danger"
    @close="confirmState = null"
    @confirm="confirmState?.onConfirm?.()"
  />
</template>
