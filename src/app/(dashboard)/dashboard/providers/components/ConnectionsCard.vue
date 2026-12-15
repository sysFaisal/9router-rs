<!-- ponytail: port 1:1 dari 9router providers/components/ConnectionsCard.js (+ CooldownTimer/ConnectionRow/AddApiKeyModal inline asal). Fetch connections/proxy/settings, swap/toggle/proxy/delete/save/strategy kini nyata ke /api/providers,/api/proxy-pools,/api/settings (gagal fetch -> error apa adanya, daftar kosong). EditConnectionModal/Select shared dipakai langsung; modal Add lokal dipertahankan karena asal adalah AddApiKeyModal inline file ini (bukan shared), hanya <select> proxynya kini Select shared. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Select from "@/shared/components/Select.vue";
import EditConnectionModal from "@/shared/components/EditConnectionModal.vue";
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

// ponytail: connections/proxy pools hanya dari fetch nyata di bawah (GET /api/providers, /api/proxy-pools?isActive=true); kosong sampai fetch selesai.
const connections = ref([]);
const cardLoading = ref(true);
const cardError = ref("");
const proxyPools = ref([]);
const showAddModal = ref(false);
const showEditModal = ref(false);
const selectedConnection = ref(null);
const providerStrategy = ref(null);
const providerStickyLimit = ref("1");
const confirmState = ref(null);

const addForm = ref({ name: "", apiKey: "", priority: 1, proxyPoolId: "__none__" });
const editForm = ref({ name: "", apiKey: "", priority: 1, proxyPoolId: "__none__" });

async function fetchConnectionsCard() {
  cardLoading.value = true;
  cardError.value = "";
  try {
    const [connRes, proxyRes, settingsRes] = await Promise.all([
      fetch("/api/providers", { cache: "no-store", credentials: "same-origin" }),
      fetch("/api/proxy-pools?isActive=true", { cache: "no-store", credentials: "same-origin" }),
      fetch("/api/settings", { cache: "no-store", credentials: "same-origin" }),
    ]);
    const connData = await connRes.json().catch(() => null);
    const proxyData = await proxyRes.json().catch(() => null);
    const settingsData = settingsRes.ok ? await settingsRes.json().catch(() => ({})) : {};
    if (!connRes.ok) throw new Error(connData?.error ? String(connData.error) : `HTTP ${connRes.status}`);
    if (!connData || !Array.isArray(connData.connections)) throw new Error("Invalid connections response");
    connections.value = connData.connections.filter((c) => c.provider === props.providerId);
    if (!proxyRes.ok) throw new Error(proxyData?.error ? String(proxyData.error) : `HTTP ${proxyRes.status}`);
    if (!proxyData || !Array.isArray(proxyData.proxyPools)) throw new Error("Invalid proxy pools response");
    proxyPools.value = proxyData.proxyPools;
    const override = (settingsData.providerStrategies || {})[props.providerId] || {};
    providerStrategy.value = override.fallbackStrategy || null;
    providerStickyLimit.value = override.stickyRoundRobinLimit != null ? String(override.stickyRoundRobinLimit) : "1";
  } catch (e) {
    connections.value = [];
    proxyPools.value = [];
    cardError.value = e?.message || "Failed to load connections";
  } finally {
    cardLoading.value = false;
  }
}
onMounted(fetchConnectionsCard);
async function saveStrategy(strategy, stickyLimit) {
  try {
    const res = await fetch("/api/settings", { cache: "no-store", credentials: "same-origin" });
    const data = res.ok ? await res.json().catch(() => ({})) : {};
    const current = data.providerStrategies || {};
    const override = {};
    if (strategy) override.fallbackStrategy = strategy;
    if (strategy === "round-robin" && stickyLimit !== "") override.stickyRoundRobinLimit = Number(stickyLimit) || 3;
    const updated = { ...current };
    if (Object.keys(override).length === 0) delete updated[props.providerId];
    else updated[props.providerId] = override;
    await fetch("/api/settings", { method: "PATCH", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ providerStrategies: updated }) });
  } catch { /* ponytail: state lokal sudah berubah; gagal diam seperti asal */ }
}
async function swapPriority(i1, i2) {
  if (i2 < 0 || i2 >= connections.value.length) return;
  const next = [...connections.value];
  [next[i1], next[i2]] = [next[i2], next[i1]];
  connections.value = next.map((c, idx) => ({ ...c, priority: idx + 1 }));
  try {
    await Promise.all([
      fetch(`/api/providers/${encodeURIComponent(next[i1].id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ priority: i1 + 1 }) }),
      fetch(`/api/providers/${encodeURIComponent(next[i2].id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ priority: i2 + 1 }) }),
    ]);
  } catch { await fetchConnectionsCard(); }
}
async function toggleActive(id, isActive) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) => (c.id === id ? { ...c, isActive } : c));
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ isActive }) });
    if (!res.ok) connections.value = snapshot;
  } catch { connections.value = snapshot; }
}
async function updateProxy(id, proxyPoolId) {
  const snapshot = connections.value;
  connections.value = connections.value.map((c) =>
    c.id === id ? { ...c, providerSpecificData: { ...c.providerSpecificData, proxyPoolId: proxyPoolId || null } } : c,
  );
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ proxyPoolId: proxyPoolId || null }) });
    if (!res.ok) connections.value = snapshot;
  } catch { connections.value = snapshot; }
}
const validating = ref(false);
const validationResult = ref(null);
const savingConn = ref(false);
const connError = ref("");
async function handleValidate() {
  validating.value = true;
  try {
    const res = await fetch("/api/providers/validate", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ provider: props.providerId, apiKey: addForm.value.apiKey }) });
    const data = await res.json().catch(() => ({}));
    validationResult.value = data.valid ? "success" : "failed";
  } catch { validationResult.value = "failed"; }
  finally { validating.value = false; }
}
async function handleSaveConnection() {
  if (!addForm.value.apiKey || savingConn.value) return;
  savingConn.value = true; connError.value = "";
  try {
    const res = await fetch("/api/providers/validate", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ provider: props.providerId, apiKey: addForm.value.apiKey }) });
    const data = await res.json().catch(() => ({}));
    validationResult.value = data.valid ? "success" : "failed";
    const payload = { provider: props.providerId, name: addForm.value.name, apiKey: addForm.value.apiKey, priority: addForm.value.priority };
    if (addForm.value.proxyPoolId && addForm.value.proxyPoolId !== "__none__") payload.proxyPoolId = addForm.value.proxyPoolId;
    const saveRes = await fetch("/api/providers", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    if (saveRes.ok) { showAddModal.value = false; await fetchConnectionsCard(); }
    else { const b = await saveRes.json().catch(() => ({})); connError.value = b.error || "Failed to save connection"; }
  } catch { connError.value = "Failed to save connection"; }
  finally { savingConn.value = false; }
}
async function handleUpdateConnection(payload) {
  const id = selectedConnection.value?.id;
  if (!id) return;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    if (res.ok) { showEditModal.value = false; await fetchConnectionsCard(); }
    else { const b = await res.json().catch(() => ({})); connError.value = b.error || "Failed to update connection"; }
  } catch { connError.value = "Failed to update connection"; }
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

function handleDelete(id) {
  confirmState.value = {
    title: "Delete Connection",
    message: "Delete this connection?",
    onConfirm: async () => {
      confirmState.value = null;
      try {
        const res = await fetch(`/api/providers/${encodeURIComponent(id)}`, { method: "DELETE", credentials: "same-origin" });
        if (res.ok) connections.value = connections.value.filter((c) => c.id !== id);
      } catch { /* ponytail: gagal diam seperti asal */ }
    },
  };
}
function onRoundRobinToggle(enabled) {
  providerStrategy.value = enabled ? "round-robin" : null;
  if (enabled && !providerStickyLimit.value) providerStickyLimit.value = "1";
  saveStrategy(providerStrategy.value, providerStickyLimit.value);
}
function statusVariant(conn) {
  return getConnectionStatusVariant(conn.isActive, conn.testStatus);
}
const hasProxyPools = computed(() => proxyPools.value.length > 0);
void hasProxyPools;
</script>

<template>
  <Card>
    <p v-if="cardLoading" class="text-sm text-text-muted mb-3">Loading connections...</p>
    <p v-else-if="cardError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500 mb-3">{{ cardError }}</p>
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
              <!-- ponytail: proxy update nyata PUT /api/providers/{id} {proxyPoolId} (updateProxy). -->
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
          <!-- ponytail: Check/Save nyata POST /api/providers/validate + POST /api/providers (handleValidate/handleSaveConnection); error server ditampilkan. apiKey tidak di-log. -->
          <Button variant="secondary" :disabled="validating" @click="handleValidate">{{ validating ? "Checking..." : "Check" }}</Button>
        </div>
      </div>
      <Input label="Priority" type="number" :model-value="addForm.priority" @update:model-value="addForm.priority = Number.parseInt($event) || 1" />
      <Select id="connections-card-add-proxy" label="Proxy Pool" :value="addForm.proxyPoolId" :options="[{ value: '__none__', label: 'None' }, ...proxyPools.map((pool) => ({ value: pool.id, label: pool.name }))]" @change="(v) => (addForm.proxyPoolId = v)" />
      <div class="flex gap-2">
        <p v-if="validationResult" class="text-xs" :class="validationResult === 'success' ? 'text-green-600' : 'text-red-500'">{{ validationResult === "success" ? "Valid" : "Invalid" }}</p>
        <p v-if="connError" class="text-xs text-red-500 break-words">{{ connError }}</p>
        <Button full-width :disabled="savingConn || !addForm.apiKey" @click="handleSaveConnection">{{ savingConn ? "Saving..." : "Save" }}</Button>
        <Button variant="ghost" full-width @click="showAddModal = false">Cancel</Button>
      </div>
    </div>
  </Modal>

  <EditConnectionModal :is-open="showEditModal" :connection="selectedConnection" :proxy-pools="proxyPools" :on-save="handleUpdateConnection" :on-close="() => (showEditModal = false)" @close="showEditModal = false" @update:is-open="(v) => (showEditModal = v)" />

  <ConfirmModal
    :is-open="!!confirmState"
    :title="confirmState?.title || 'Confirm'"
    :message="confirmState?.message"
    variant="danger"
    @close="confirmState = null"
    @confirm="confirmState?.onConfirm?.()"
  />
</template>
