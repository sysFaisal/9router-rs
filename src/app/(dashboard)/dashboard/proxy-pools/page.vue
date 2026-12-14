<!-- ponytail: port visual 1:1 dari 9router proxy-pools/page.js. Daftar dari GET /api/proxy-pools nyata dengan fallback previewProxyPools; Save=POST/PUT /api/proxy-pools, Delete=DELETE /api/proxy-pools/{id}; test/toggle/bulk/health/batch-import/deploy-relay tetap disabled no-op (backend punya route test/deploy tapi Leptos referensi membiarkannya no-op). -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";

function getStatusVariant(status) {
  if (status === "active") return "success";
  if (status === "error") return "error";
  return "default";
}

function formatDateTime(value) {
  if (!value) return "Never";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "Never";
  return date.toLocaleString();
}

function normalizeFormData(data = {}) {
  return {
    name: data.name || "",
    proxyUrl: data.proxyUrl || "",
    noProxy: data.noProxy || "",
    isActive: data.isActive !== false,
    strictProxy: data.strictProxy === true,
  };
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProxyPools = [
  { id: "preview-pool-1", name: "Office Proxy", proxyUrl: "http://127.0.0.1:7897", noProxy: "localhost,127.0.0.1,.internal", isActive: true, type: "manual", testStatus: "active", lastTestedAt: "2026-01-15T10:30:00.000Z", lastError: "", boundConnectionCount: 2 },
  { id: "preview-pool-2", name: "Vercel Relay", proxyUrl: "https://preview-relay.vercel.app", noProxy: "", isActive: true, type: "vercel", testStatus: "unknown", lastTestedAt: null, lastError: "", boundConnectionCount: 0 },
  { id: "preview-pool-3", name: "Backup Proxy", proxyUrl: "socks5://127.0.0.1:1080", noProxy: "", isActive: false, type: "manual", testStatus: "error", lastTestedAt: "2026-02-20T14:00:00.000Z", lastError: "Connection timed out", boundConnectionCount: 0 },
];

const proxyPools = ref(previewProxyPools.map((pool) => ({ ...pool })));
const loading = ref(false);
const showFormModal = ref(false);
const showBatchImportModal = ref(false);
const showVercelModal = ref(false);
const showCloudflareModal = ref(false);
const showDenoModal = ref(false);
const showNetlifyModal = ref(false);
const showRelayMenu = ref(false);
const editingProxyPool = ref(null);
const formData = ref(normalizeFormData());
const batchImportText = ref("");
const vercelForm = ref({ vercelToken: "", projectName: "vercel-relay" });
const cloudflareForm = ref({ accountId: "", apiToken: "", projectName: "cloudflare-relay" });
const denoForm = ref({ denoToken: "", orgDomain: "", projectName: "" });
const netlifyForm = ref({ netlifyToken: "", projectName: "netlify-relay" });
const saving = ref(false);
const importing = ref(false);
const deploying = ref(false);
const testingId = ref(null);
const selectedPoolIds = ref([]);
const statusFilter = ref("all");
const healthChecking = ref(false);
const healthProgress = ref({ current: 0, total: 0 });
const bulkBusy = ref(false);
const confirmState = ref(null);
const relayMenuRef = ref(null);
const selectionAnchorRef = ref(null);

const visiblePools = computed(() => {
  if (statusFilter.value === "enabled") return proxyPools.value.filter((pool) => pool.isActive === true);
  if (statusFilter.value === "disabled") return proxyPools.value.filter((pool) => pool.isActive !== true);
  return proxyPools.value;
});
const selectedIds = computed(() => visiblePools.value.filter((pool) => selectedPoolIds.value.includes(pool.id)).map((pool) => pool.id));
const activeCount = computed(() => proxyPools.value.filter((pool) => pool.isActive === true).length);
const allSelected = computed(() => visiblePools.value.length > 0 && selectedIds.value.length === visiblePools.value.length);

async function handleTestPool(poolId) {
  if (!poolId || testingId.value) return;
  testingId.value = poolId;
  pageError.value = "";
  try {
    const res = await fetch(`/api/proxy-pools/${encodeURIComponent(poolId)}/test`, { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { pageError.value = data.error || "Failed to test proxy"; return; }
    await refetchPools();
    if (!data.ok) pageError.value = "Proxy test failed";
  } catch { pageError.value = "Failed to test proxy"; }
  finally { testingId.value = null; }
}
async function handleTogglePool(pool) {
  const next = !pool.isActive;
  const snapshot = proxyPools.value;
  proxyPools.value = proxyPools.value.map((p) => (p.id === pool.id ? { ...p, isActive: next } : p));
  try {
    const res = await fetch(`/api/proxy-pools/${encodeURIComponent(pool.id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ isActive: next }) });
    if (!res.ok) { proxyPools.value = snapshot; const b = await res.json().catch(() => ({})); pageError.value = b.error || "Failed to update active state"; }
  } catch { proxyPools.value = snapshot; pageError.value = "Failed to update active state"; }
}
async function bulkSetActive(isActive) {
  const targets = selectedIds.value.length > 0 ? selectedIds.value : visiblePools.value.map((p) => p.id);
  if (!targets.length || bulkBusy.value) return;
  bulkBusy.value = true; pageError.value = "";
  try {
    let ok = 0; let failed = 0;
    for (const id of targets) {
      try {
        const res = await fetch(`/api/proxy-pools/${encodeURIComponent(id)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ isActive }) });
        if (res.ok) ok += 1; else failed += 1;
      } catch { failed += 1; }
    }
    await refetchPools();
    if (failed) pageError.value = `${isActive ? "Activated" : "Deactivated"} ${ok}, failed ${failed}`;
  } finally { bulkBusy.value = false; }
}
function askBulkDelete() {
  if (!selectedIds.value.length) return;
  confirmState.value = { title: "Delete Proxy Pools", message: `Delete ${selectedIds.value.length} proxy pool(s)?`, bulk: true };
}
async function handleHealthCheck() {
  const targets = selectedIds.value.length > 0 ? visiblePools.value.filter((p) => selectedIds.value.includes(p.id)) : visiblePools.value;
  if (!targets.length || healthChecking.value) return;
  healthChecking.value = true;
  healthProgress.value = { current: 0, total: targets.length };
  pageError.value = "";
  let alive = 0; const deadIds = []; let done = 0;
  const queue = [...targets];
  const worker = async () => {
    while (queue.length > 0) {
      const pool = queue.shift();
      if (!pool) break;
      try {
        const res = await fetch(`/api/proxy-pools/${encodeURIComponent(pool.id)}/test`, { method: "POST", credentials: "same-origin" });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok) alive += 1; else deadIds.push(pool.id);
      } catch { deadIds.push(pool.id); }
      done += 1;
      healthProgress.value = { current: done, total: targets.length };
    }
  };
  try {
    await Promise.all(Array.from({ length: Math.min(10, targets.length) }, worker));
    await refetchPools();
    if (deadIds.length > 0) {
      confirmState.value = { title: "Disable Dead Proxies", message: `Alive: ${alive}, Dead: ${deadIds.length}.\n\nDisable ${deadIds.length} dead proxies?`, deadIds: [...deadIds] };
    }
  } finally {
    healthChecking.value = false;
    healthProgress.value = { current: 0, total: 0 };
  }
}
function parseProxyLine(line) {
  const trimmed = line.trim();
  if (!trimmed) return null;
  if (trimmed.includes("://")) {
    const parsed = new URL(trimmed);
    const hostLabel = parsed.port ? `${parsed.hostname}:${parsed.port}` : parsed.hostname;
    return { proxyUrl: parsed.toString(), name: `Imported ${hostLabel}` };
  }
  const parts = trimmed.split(":");
  if (parts.length === 4) {
    const [host, port, username, password] = parts;
    if (!host || !port || !username || !password) throw new Error("Invalid host:port:user:pass format");
    const proxyUrl = `http://${encodeURIComponent(username)}:${encodeURIComponent(password)}@${host}:${port}`;
    const parsed = new URL(proxyUrl);
    return { proxyUrl: parsed.toString(), name: `Imported ${host}:${port}` };
  }
  throw new Error("Unsupported format");
}
async function handleBatchImport() {
  if (importing.value) return;
  const lines = batchImportText.value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  if (!lines.length) return;
  formError.value = "";
  importing.value = true;
  try {
    const parsedEntries = [];
    for (const line of lines) {
      try { const e = parseProxyLine(line); if (e) parsedEntries.push(e); } catch (err) { formError.value = err?.message || "Invalid proxy line"; }
    }
    if (formError.value || !parsedEntries.length) return;
    const existingKeys = new Set(proxyPools.value.map((pool) => `${(pool.proxyUrl || "").trim()}|||${(pool.noProxy || "").trim()}`));
    let created = 0; let skipped = 0; let failed = 0;
    for (const entry of parsedEntries) {
      const dedupeKey = `${entry.proxyUrl}|||`;
      if (existingKeys.has(dedupeKey)) { skipped += 1; continue; }
      try {
        const res = await fetch("/api/proxy-pools", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ name: entry.name, proxyUrl: entry.proxyUrl, noProxy: "", isActive: true }) });
        if (res.ok) { created += 1; existingKeys.add(dedupeKey); } else failed += 1;
      } catch { failed += 1; }
    }
    await refetchPools();
    closeBatchImportModal();
    pageError.value = `Batch import completed: Created ${created}, Skipped ${skipped}, Failed ${failed}`;
  } catch { pageError.value = "Batch import failed"; }
  finally { importing.value = false; }
}
async function handleDeploy(kind) {
  if (deploying.value) return;
  const forms = { vercel: vercelForm, cloudflare: cloudflareForm, deno: denoForm, netlify: netlifyForm };
  const closers = { vercel: closeVercelModal, cloudflare: closeCloudflareModal, deno: closeDenoModal, netlify: closeNetlifyModal };
  const form = forms[kind];
  if (kind === "cloudflare" && !(form.value.accountId?.trim() && form.value.apiToken?.trim())) return;
  if (kind === "deno" && !form.value.denoToken?.trim()) return;
  if (kind === "netlify" && !form.value.netlifyToken?.trim()) return;
  if (kind === "vercel" && !form.value.vercelToken?.trim()) return;
  deploying.value = true; pageError.value = "";
  try {
    const res = await fetch(`/api/proxy-pools/${kind}-deploy`, { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(form.value) });
    const data = await res.json().catch(() => ({}));
    if (res.ok) { await refetchPools(); closers[kind](); pageError.value = `Deployed: ${data.deployUrl || ""}`; }
    else pageError.value = data.error || "Deploy failed";
  } catch { pageError.value = "Deploy failed"; }
  finally { deploying.value = false; }
}

const formError = ref("");
const pageError = ref("");
const deleteBusy = ref(false);

function apiErrorMessage(err, body) {
  if (body && typeof body.error === "string" && body.error.trim()) return body.error;
  if (err) return "Tidak dapat terhubung ke server.";
  return "Permintaan gagal. Silakan coba lagi.";
}

// ponytail: boundConnectionCount tidak ada di row API biasa; GET tanpa includeUsage selalu 0 tanpa fabrikasi (Leptos set 0).
function poolFromApi(v) {
  if (!v || typeof v.id !== "string" || !v.id.trim()) return null;
  return {
    id: v.id,
    name: typeof v.name === "string" ? v.name : "",
    proxyUrl: typeof v.proxyUrl === "string" ? v.proxyUrl : "",
    noProxy: typeof v.noProxy === "string" ? v.noProxy : "",
    isActive: v.isActive !== false,
    type: typeof v.type === "string" && v.type.trim() ? v.type.trim() : "http",
    testStatus: typeof v.testStatus === "string" && v.testStatus.trim() ? v.testStatus : "unknown",
    lastTestedAt: typeof v.lastTestedAt === "string" ? v.lastTestedAt : null,
    lastError: typeof v.lastError === "string" ? v.lastError : "",
    boundConnectionCount: 0,
  };
}

async function refetchPools() {
  try {
    const res = await fetch("/api/proxy-pools", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    const items = Array.isArray(data?.proxyPools) ? data.proxyPools : [];
    proxyPools.value = items.map(poolFromApi).filter(Boolean);
  } catch {
    // ponytail: preview tampil selama/gagal load.
  }
}
onMounted(refetchPools);

async function handleSavePool() {
  if (saving.value) return;
  saving.value = true;
  formError.value = "";
  const editingId = editingProxyPool.value?.id || "";
  const body = {
    name: formData.value.name,
    proxyUrl: formData.value.proxyUrl,
    noProxy: formData.value.noProxy,
    isActive: formData.value.isActive === true,
    strictProxy: formData.value.strictProxy === true,
  };
  try {
    const res = await fetch(editingId ? `/api/proxy-pools/${encodeURIComponent(editingId)}` : "/api/proxy-pools", {
      method: editingId ? "PUT" : "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      let parsed = null;
      try { parsed = await res.json(); } catch { /* abaikan */ }
      formError.value = apiErrorMessage(null, parsed);
      return;
    }
    closeFormModal();
    await refetchPools();
  } catch (err) {
    formError.value = apiErrorMessage(err, null);
  } finally {
    saving.value = false;
  }
}

function askDeletePool(pool) {
  pageError.value = "";
  confirmState.value = { title: "Confirm", message: `Delete proxy pool "${pool.name}"?`, id: pool.id };
}

async function handleConfirmDelete() {
  if (deleteBusy.value) return;
  if (confirmState.value?.bulk) {
    const targets = [...new Set(selectedIds.value)];
    confirmState.value = null;
    selectedPoolIds.value = [];
    deleteBusy.value = true; bulkBusy.value = true;
    try {
      let ok = 0; let failed = 0;
      for (const tid of targets) {
        try {
          const res = await fetch(`/api/proxy-pools/${encodeURIComponent(tid)}`, { method: "DELETE", credentials: "same-origin" });
          if (res.ok) ok += 1; else failed += 1;
        } catch { failed += 1; }
      }
      await refetchPools();
      if (failed) pageError.value = `Deleted ${ok}, failed ${failed}`;
    } finally { deleteBusy.value = false; bulkBusy.value = false; }
    return;
  }
  if (confirmState.value?.deadIds?.length) {
    const deadIds = [...confirmState.value.deadIds];
    confirmState.value = null;
    deleteBusy.value = true; bulkBusy.value = true;
    try {
      for (const tid of deadIds) {
        try { await fetch(`/api/proxy-pools/${encodeURIComponent(tid)}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ isActive: false }) }); } catch { /* abaikan */ }
      }
      await refetchPools();
    } finally { deleteBusy.value = false; bulkBusy.value = false; }
    return;
  }
  const id = confirmState.value?.id;
  if (!id) return;
  deleteBusy.value = true;
  try {
    const res = await fetch(`/api/proxy-pools/${encodeURIComponent(id)}`, { method: "DELETE", credentials: "same-origin" });
    confirmState.value = null;
    if (!res.ok) {
      let parsed = null;
      try { parsed = await res.json(); } catch { /* abaikan */ }
      pageError.value = apiErrorMessage(null, parsed);
      return;
    }
    selectedPoolIds.value = selectedPoolIds.value.filter((selectedId) => selectedId !== id);
    await refetchPools();
  } catch (err) {
    confirmState.value = null;
    pageError.value = apiErrorMessage(err, null);
  } finally {
    deleteBusy.value = false;
  }
}

function resetForm() {
  editingProxyPool.value = null;
  formData.value = normalizeFormData();
  formError.value = "";
}

function openCreateModal() {
  resetForm();
  showFormModal.value = true;
}

function openEditModal(proxyPool) {
  editingProxyPool.value = proxyPool;
  formData.value = normalizeFormData(proxyPool);
  formError.value = "";
  showFormModal.value = true;
}

function closeFormModal() {
  showFormModal.value = false;
  resetForm();
}

function toggleSelect(id, checked, shiftKey) {
  const ids = visiblePools.value.map((pool) => pool.id);
  const selected = new Set(selectedIds.value);
  const index = ids.indexOf(id);
  if (index === -1) return;
  const anchor = shiftKey ? ids.indexOf(selectionAnchorRef.value) : -1;
  const range = anchor === -1 ? [id] : ids.slice(Math.min(anchor, index), Math.max(anchor, index) + 1);
  for (const target of range) {
    if (checked) selected.add(target);
    else selected.delete(target);
  }
  selectedPoolIds.value = ids.filter((target) => selected.has(target));
  selectionAnchorRef.value = id;
}

function toggleSelectAll() {
  selectedPoolIds.value = allSelected.value ? [] : visiblePools.value.map((pool) => pool.id);
  selectionAnchorRef.value = null;
}

function clearSelection() {
  selectedPoolIds.value = [];
  selectionAnchorRef.value = null;
}

function openBatchImportModal() {
  batchImportText.value = "";
  showBatchImportModal.value = true;
}

function closeBatchImportModal() {
  if (importing.value) return;
  showBatchImportModal.value = false;
}

function openVercelModal() {
  vercelForm.value = { vercelToken: "", projectName: "vercel-relay" };
  showVercelModal.value = true;
}

function closeVercelModal() {
  if (deploying.value) return;
  showVercelModal.value = false;
}

function openCloudflareModal() {
  cloudflareForm.value = { accountId: "", apiToken: "", projectName: "cloudflare-relay" };
  showCloudflareModal.value = true;
}

function closeCloudflareModal() {
  if (deploying.value) return;
  showCloudflareModal.value = false;
}

function openDenoModal() {
  denoForm.value = { denoToken: "", orgDomain: "", projectName: "" };
  showDenoModal.value = true;
}

function closeDenoModal() {
  if (deploying.value) return;
  showDenoModal.value = false;
}

function openNetlifyModal() {
  netlifyForm.value = { netlifyToken: "", projectName: "netlify-relay" };
  showNetlifyModal.value = true;
}

function closeNetlifyModal() {
  if (deploying.value) return;
  showNetlifyModal.value = false;
}
</script>

<template>
  <div v-if="loading" class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:gap-6 sm:px-0">
    <div class="animate-pulse rounded-[18px] lg-surface p-6">
      <div class="flex items-center justify-between mb-4">
        <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-4 w-24" />
        <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 size-10 rounded-[10px]" />
      </div>
      <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-8 w-16 mb-2" />
      <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-3 w-20" />
    </div>
    <div class="animate-pulse rounded-[18px] lg-surface p-6">
      <div class="flex items-center justify-between mb-4">
        <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-4 w-24" />
        <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 size-10 rounded-[10px]" />
      </div>
      <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-8 w-16 mb-2" />
      <div class="animate-pulse rounded-[10px] bg-black/5 dark:bg-white/10 h-3 w-20" />
    </div>
  </div>

  <div v-else class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:gap-6 sm:px-0">
    <p v-if="pageError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ pageError }}</p>
    <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
      <div class="min-w-0">
        <h1 class="text-xl font-semibold sm:text-2xl">Proxy Pools</h1>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:flex sm:items-center">
        <div ref="relayMenuRef" class="relative">
          <Button
            size="sm"
            variant="secondary"
            icon="rocket_launch"
            :aria-expanded="showRelayMenu"
            aria-haspopup="menu"
            aria-controls="relay-menu"
            @click="showRelayMenu = !showRelayMenu"
          >
            Deploy Relay
            <span class="material-symbols-outlined ml-1 text-[18px]">
              {{ showRelayMenu ? "expand_less" : "expand_more" }}
            </span>
          </Button>

          <div v-if="showRelayMenu" id="relay-menu" role="menu" aria-label="Deploy relay" class="absolute left-0 top-full z-50 mt-1 w-48 rounded-[16px] lg-menu p-1.5 sm:left-auto sm:right-0">
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
              @click="openCloudflareModal(); showRelayMenu = false"
            >
              <span class="material-symbols-outlined text-[20px] text-orange-500">cloud</span>
              Cloudflare Relay
            </button>
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
              @click="openVercelModal(); showRelayMenu = false"
            >
              <span class="material-symbols-outlined text-[20px] text-blue-500">cloud_upload</span>
              Vercel Relay
            </button>
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
              @click="openDenoModal(); showRelayMenu = false"
            >
              <span class="material-symbols-outlined text-[20px] text-green-500">terminal</span>
              Deno Relay
            </button>
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-text-main transition-colors hover:bg-black/5 dark:hover:bg-white/5"
              @click="openNetlifyModal(); showRelayMenu = false"
            >
              <span class="material-symbols-outlined text-[20px] text-teal-500">deployed_code</span>
              Netlify Relay
            </button>
          </div>
        </div>

        <Button size="sm" variant="secondary" icon="upload" @click="openBatchImportModal">
          Batch Import
        </Button>
        <Button size="sm" icon="add" @click="openCreateModal">Add Proxy Pool</Button>
      </div>
    </div>

    <Card>
      <div class="mb-4 flex flex-wrap items-center gap-2">
        <label class="flex items-center gap-2 text-xs text-text-muted">
          Status
          <select
            id="proxy-pool-status-filter"
            v-model="statusFilter"
            :disabled="bulkBusy || healthChecking"
            class="rounded-lg border border-border bg-background px-2 py-1.5 text-sm text-text-main"
            @change="clearSelection"
          >
            <option value="all">All</option>
            <option value="enabled">Enabled</option>
            <option value="disabled">Disabled</option>
          </select>
        </label>
        <label v-if="visiblePools.length > 0" class="flex items-center gap-1.5 text-xs text-text-muted cursor-pointer">
          <input
            type="checkbox"
            :checked="allSelected"
            :disabled="bulkBusy || healthChecking"
            class="size-4 rounded border-black/20 dark:border-white/20"
            @change="toggleSelectAll"
          />
          {{ allSelected ? "Unselect visible" : "Select all visible" }}
        </label>
        <Badge variant="default">Total: {{ proxyPools.length }}</Badge>
        <Badge variant="success">Active: {{ activeCount }}</Badge>
        <span class="text-xs text-text-muted">Showing {{ visiblePools.length }} · Shift+click to select a range</span>
      </div>

      <div v-if="selectedIds.length > 0 || healthChecking" class="mb-4 flex flex-wrap items-center gap-2 rounded-lg border border-brand-500/30 bg-brand-500/5 px-3 py-2">
        <span class="material-symbols-outlined text-[18px] text-primary">checklist</span>
        <span class="text-xs font-medium text-primary">
          {{ selectedIds.length > 0 ? `${selectedIds.length} selected` : "Visible pools" }}
        </span>
        <div class="ml-auto flex flex-wrap items-center gap-2">
                    <Button
            size="sm"
            :icon="healthChecking ? 'progress_activity' : 'health_and_safety'"
            :disabled="healthChecking"
            @click="handleHealthCheck"
          >
            {{ healthChecking ? `Checking ${healthProgress.current}/${healthProgress.total}` : "Health Check" }}
          </Button>
          <template v-if="selectedIds.length > 0">
            <Button size="sm" variant="secondary" icon="toggle_on" :disabled="bulkBusy || healthChecking" @click="bulkSetActive(true)">
              Activate
            </Button>
            <Button size="sm" variant="secondary" icon="toggle_off" :disabled="bulkBusy || healthChecking" @click="bulkSetActive(false)">
              Deactivate
            </Button>
            <Button size="sm" variant="secondary" icon="delete" :disabled="bulkBusy || healthChecking" @click="askBulkDelete">
              Delete
            </Button>
            <Button size="sm" variant="ghost" @click="clearSelection" :disabled="bulkBusy || healthChecking">
              Clear
            </Button>
          </template>
        </div>
      </div>

      <div v-if="proxyPools.length === 0" class="text-center py-10">
        <p class="text-text-main font-medium mb-1">No proxy pool entries yet</p>
        <p class="text-sm text-text-muted mb-4">
          Create a proxy pool entry, then assign it to connections.
        </p>
        <Button icon="add" @click="openCreateModal">Add Proxy Pool</Button>
      </div>
      <p v-else-if="visiblePools.length === 0" class="py-10 text-center text-sm text-text-muted">No proxy pools match this status.</p>
      <div v-else class="flex flex-col divide-y divide-black/[0.04] dark:divide-white/[0.05]">
        <div v-for="pool in visiblePools" :key="pool.id" class="flex flex-col gap-3 py-3 sm:flex-row sm:items-center sm:justify-between">
          <div class="flex items-start gap-3 min-w-0 flex-1">
            <input
              type="checkbox"
              :checked="selectedIds.includes(pool.id)"
              :disabled="bulkBusy || healthChecking"
              :aria-label="`Select ${pool.name}`"
              class="mt-1 size-4 shrink-0 rounded border-black/20 dark:border-white/20"
              @change="toggleSelect(pool.id, $event.target.checked, $event.nativeEvent.shiftKey === true)"
            />
            <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2 flex-wrap">
              <p class="min-w-0 max-w-full truncate text-sm font-medium sm:max-w-[18rem]">{{ pool.name }}</p>
              <Badge :variant="getStatusVariant(pool.testStatus)" size="sm" dot>
                {{ pool.testStatus || "unknown" }}
              </Badge>
              <Badge :variant="pool.isActive ? 'success' : 'default'" size="sm">
                {{ pool.isActive ? "active" : "inactive" }}
              </Badge>
              <Badge v-if="pool.type === 'vercel'" variant="default" size="sm">vercel relay</Badge>
              <Badge v-if="pool.type === 'cloudflare'" variant="default" size="sm">cloudflare relay</Badge>
              <Badge v-if="pool.type === 'deno'" variant="default" size="sm">deno relay</Badge>
              <Badge v-if="pool.type === 'netlify'" variant="default" size="sm">netlify relay</Badge>
              <Badge variant="default" size="sm">
                {{ pool.boundConnectionCount || 0 }} bound
              </Badge>
            </div>
            <p class="text-xs text-text-muted truncate mt-1">{{ pool.proxyUrl }}</p>
            <p v-if="pool.noProxy" class="text-xs text-text-muted truncate">No proxy: {{ pool.noProxy }}</p>
            <p class="text-[11px] text-text-muted mt-1">
              Last tested: {{ formatDateTime(pool.lastTestedAt) }}
              <span v-if="pool.lastError"> · {{ pool.lastError }}</span>
            </p>
            </div>
          </div>

          <div class="flex items-center justify-end gap-1">
                        <Toggle
              size="sm"
              :checked="pool.isActive === true"
              :title="pool.isActive ? 'Disable' : 'Enable'"
              :disabled="bulkBusy || healthChecking"
              @change="handleTogglePool(pool)"
            />
            <button
              type="button"
              class="p-2 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary"
              title="Test proxy"
              :disabled="testingId === pool.id"
              @click="handleTestPool(pool.id)"
            >
              <span
                class="material-symbols-outlined text-[18px]"
                :style="testingId === pool.id ? { animation: 'spin 1s linear infinite' } : undefined"
              >
                {{ testingId === pool.id ? "progress_activity" : "science" }}
              </span>
            </button>
            <button
              type="button"
              class="p-2 rounded hover:bg-black/5 dark:hover:bg-white/5 text-text-muted hover:text-primary"
              title="Edit"
              @click="openEditModal(pool)"
            >
              <span class="material-symbols-outlined text-[18px]">edit</span>
            </button>
            <button
              type="button"
              class="p-2 rounded hover:bg-red-500/10 text-red-500"
              title="Delete"
              @click="askDeletePool(pool)"
            >
              <span class="material-symbols-outlined text-[18px]">delete</span>
            </button>
          </div>
        </div>
      </div>
    </Card>

    <Modal
      :is-open="showBatchImportModal"
      title="Batch Import Proxies"
      @close="closeBatchImportModal"
    >
      <div class="flex flex-col gap-4">
        <div>
          <label for="batch-proxy-text" class="text-sm font-medium text-text-main mb-1 block">Paste Proxy List (One per line)</label>
          <textarea
            id="batch-proxy-text"
            v-model="batchImportText"
            :placeholder="'http://user:pass@127.0.0.1:7897\n127.0.0.1:7897:user:pass'"
            class="w-full min-h-[180px] py-2.5 px-3.5 text-sm text-text-main lg-inset rounded-[14px] focus:outline-none focus:ring-2 focus:ring-primary/25 focus:border-primary/50 transition-all"
          />
          <p class="text-xs text-text-muted mt-1">
            Supported formats: protocol://user:pass@host:port, host:port:user:pass
          </p>
        </div>

        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <Button fullWidth :disabled="importing || !batchImportText.trim()" @click="handleBatchImport">
            {{ importing ? "Importing..." : "Import" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="importing" @click="closeBatchImportModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showVercelModal"
      title="Deploy Vercel Relay"
      @close="closeVercelModal"
    >
      <div class="flex flex-col gap-4">
        <div class="rounded-lg bg-blue-500/5 border border-blue-500/10 p-3 flex flex-col gap-1.5">
          <p class="text-sm text-text-main font-medium">What is Vercel Relay?</p>
          <p class="text-xs text-text-muted">
            Deploys an edge relay function to Vercel. All AI provider requests will be forwarded through Vercel's edge network, masking your real IP from providers.
          </p>
          <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
            <li>Your IP is replaced by Vercel's dynamic edge IPs (hundreds of IPs across 20+ global regions)</li>
            <li>Vercel serves millions of apps — providers can't block Vercel IPs without affecting legitimate traffic</li>
            <li>Free tier: 100GB bandwidth/month, 500K edge invocations</li>
            <li>Deploy multiple relays on different accounts for more IP diversity</li>
          </ul>
        </div>
        <Input
          label="Vercel API Token"
          v-model="vercelForm.vercelToken"
          placeholder="your-vercel-api-token"
          hint="Token is used once for deployment and not stored. Get token →"
          type="password"
        />
        <Input
          label="Project Name"
          v-model="vercelForm.projectName"
          placeholder="my-relay"
          hint="Unique name for your Vercel project. Leave empty for auto-generated name."
        />
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <Button
            fullWidth
            :disabled="deploying"
            @click="handleDeploy('vercel')"
          >
            {{ deploying ? "Deploying... (may take ~1 min)" : "Deploy" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="deploying" @click="closeVercelModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showCloudflareModal"
      title="Deploy Cloudflare Relay"
      @close="closeCloudflareModal"
    >
      <div class="flex flex-col gap-4">
        <div class="rounded-lg bg-orange-500/5 border border-orange-500/10 p-3 flex flex-col gap-1.5">
          <p class="text-sm text-text-main font-medium">What is Cloudflare Relay?</p>
          <p class="text-xs text-text-muted">
            Deploys a Cloudflare Worker as a proxy relay. All AI provider requests will be forwarded through Cloudflare's global edge network.
          </p>
          <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
            <li>High performance global routing and IP masking via Cloudflare Workers</li>
            <li>Free tier: 100,000 requests per day</li>
            <li>Requires Cloudflare Account ID and a Workers API Token (Edit Workers permission)</li>
          </ul>
          <div class="mt-2 pt-2 border-t border-orange-500/10 text-xs text-text-muted">
            <p class="font-medium text-text-main mb-1">How to generate your API Token:</p>
            <ol class="list-decimal pl-4 space-y-0.5">
              <li>Go to <b>My Profile</b> → <b>API Tokens</b> → <b>Create Token</b></li>
              <li>Scroll down to <b>Custom Token</b> and click <b>Get started</b></li>
              <li>Under <b>Permissions</b>: Account | Workers Scripts | Edit</li>
              <li>Under <b>Account Resources</b>: Include | Account | <i>Your Account Name</i></li>
              <li>Click <b>Continue to summary</b> → <b>Create Token</b></li>
            </ol>
          </div>
        </div>
        <Input
          label="Account ID"
          v-model="cloudflareForm.accountId"
          placeholder="your-cloudflare-account-id"
          hint="Found on the right side of the Cloudflare dashboard overview page."
        />
        <Input
          label="API Token"
          v-model="cloudflareForm.apiToken"
          placeholder="your-cloudflare-api-token"
          hint="Requires &quot;Workers Scripts: Edit&quot; permission. Get token →"
          type="password"
        />
        <Input
          label="Worker Name"
          v-model="cloudflareForm.projectName"
          placeholder="my-relay"
          hint="Unique name for your Cloudflare Worker. Leave empty for auto-generated name."
        />
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <Button
            fullWidth
            :disabled="deploying"
            @click="handleDeploy('cloudflare')"
          >
            {{ deploying ? "Deploying..." : "Deploy Worker" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="deploying" @click="closeCloudflareModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showDenoModal"
      title="Deploy Deno Relay"
      @close="closeDenoModal"
    >
      <div class="flex flex-col gap-4">
        <div class="rounded-lg bg-black/5 dark:bg-white/5 border border-black/10 dark:border-white/10 p-3 flex flex-col gap-1.5">
          <p class="text-sm text-text-main font-medium">What is Deno Relay?</p>
          <p class="text-xs text-text-muted">
            Deploys a relay worker to Deno Deploy's global edge network. All AI provider requests are forwarded through Deno's edge, masking your real IP.
          </p>
          <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
            <li>Deno Deploy v2 runs on a high-performance global edge network</li>
            <li>Free tier: 1M requests & 100GiB outbound traffic per month</li>
            <li>No per-request CPU time limits (unlike Vercel/Cloudflare)</li>
            <li>Support up to 20 active apps & 50 custom domains</li>
            <li>Deploy multiple relays for maximum IP diversity</li>
          </ul>
          <div class="mt-2 pt-2 border-t border-black/10 dark:border-white/10 text-xs text-text-muted">
            <p class="font-medium text-text-main mb-1">How to generate API token:</p>
            <ol class="list-decimal pl-4 space-y-0.5">
              <li>Go to <b>console.deno.com</b></li>
              <li>Select your <b>Organization</b> → <b>Settings</b> → <b>Organization Tokens</b></li>
              <li>Create a <b>Organization Token</b> (prefix <b>ddo_</b>)</li>
            </ol>
          </div>
        </div>
        <Input
          label="Deno Deploy API Token"
          v-model="denoForm.denoToken"
          placeholder="ddo_xxxxxxxxxxxxxxxx"
          hint="Token is used once for deployment, not stored. Found in Organization Settings."
          type="password"
        />
        <Input
          label="Organization Domain"
          v-model="denoForm.orgDomain"
          placeholder="your-org.deno.net"
          hint="Organization's default domain. Your relay URL will be in the format: https://my-relay.your-org.deno.net"
        />
        <Input
          label="App Name"
          v-model="denoForm.projectName"
          placeholder="deno-relay"
          hint="Unique app name. Leave empty for auto-generated name."
        />
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <Button
            fullWidth
            :disabled="deploying"
            @click="handleDeploy('deno')"
          >
            {{ deploying ? "Deploying..." : "Deploy Relay" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="deploying" @click="closeDenoModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showNetlifyModal"
      title="Deploy Netlify Relay"
      @close="closeNetlifyModal"
    >
      <div class="flex flex-col gap-4">
        <div class="rounded-lg bg-teal-500/5 border border-teal-500/10 p-3 flex flex-col gap-1.5">
          <p class="text-sm text-text-main font-medium">What is Netlify Relay?</p>
          <p class="text-xs text-text-muted">
            Deploys a serverless relay function to Netlify's global edge network. All AI provider requests are forwarded through Netlify's edge, masking your real IP.
          </p>
          <ul class="text-xs text-text-muted list-disc pl-4 space-y-0.5">
            <li>Runs on Netlify Functions with a 60-second execution limit and streaming support</li>
            <li>Free tier: 125,000 function invocations and 100GB bandwidth per month</li>
            <li>Relay URL format: https://your-site.netlify.app/.netlify/functions/relay</li>
            <li>Deploy multiple relays on different accounts for more IP diversity</li>
          </ul>
          <div class="mt-2 pt-2 border-t border-teal-500/10 text-xs text-text-muted">
            <p class="font-medium text-text-main mb-1">How to generate API token:</p>
            <ol class="list-decimal pl-4 space-y-0.5">
              <li>Go to <b>User Settings</b> → <b>Applications</b> → <b>Personal access tokens</b></li>
              <li>Select <b>New access token</b> and generate a token</li>
              <li>Copy the token — you won't see it again after leaving the page</li>
            </ol>
          </div>
        </div>
        <Input
          label="Netlify API Token"
          v-model="netlifyForm.netlifyToken"
          placeholder="nfp_xxxxxxxxxxxxxxxx"
          hint="Token is used once for deployment and not stored. Get token →"
          type="password"
        />
        <Input
          label="Site Name"
          v-model="netlifyForm.projectName"
          placeholder="netlify-relay"
          hint="Unique site name (lowercase letters, numbers, hyphens). Your relay URL will be https://site-name.netlify.app/.netlify/functions/relay"
        />
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <Button
            fullWidth
            :disabled="deploying"
            @click="handleDeploy('netlify')"
          >
            {{ deploying ? "Deploying... (may take ~1 min)" : "Deploy" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="deploying" @click="closeNetlifyModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <Modal
      :is-open="showFormModal"
      :title="editingProxyPool ? 'Edit Proxy Pool' : 'Add Proxy Pool'"
      @close="closeFormModal"
    >
      <div class="flex flex-col gap-4">
        <Input
          label="Name"
          v-model="formData.name"
          placeholder="Office Proxy"
        />
        <Input
          label="Proxy URL"
          v-model="formData.proxyUrl"
          placeholder="http://127.0.0.1:7897"
        />
        <Input
          label="No Proxy"
          v-model="formData.noProxy"
          placeholder="localhost,127.0.0.1,.internal"
          hint="Comma-separated hosts/domains to bypass proxy"
        />

        <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p class="font-medium text-sm">Active</p>
            <p class="text-xs text-text-muted">Inactive pools are ignored by runtime resolution.</p>
          </div>
          <Toggle
            :checked="formData.isActive === true"
            :disabled="saving"
            @change="formData.isActive = !formData.isActive"
          />
        </div>

        <div class="flex flex-col gap-3 rounded-lg border border-border/50 p-3 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p class="font-medium text-sm">Strict Proxy</p>
            <p class="text-xs text-text-muted">Fail request if proxy is unreachable instead of falling back to direct.</p>
          </div>
          <Toggle
            :checked="formData.strictProxy === true"
            :disabled="saving"
            @change="formData.strictProxy = !formData.strictProxy"
          />
        </div>

        <p v-if="formError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ formError }}</p>

        <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
          <Button
            fullWidth
            :disabled="saving"
            @click="handleSavePool"
          >
            {{ saving ? "Saving..." : "Save" }}
          </Button>
          <Button fullWidth variant="ghost" :disabled="saving" @click="closeFormModal">
            Cancel
          </Button>
        </div>
      </div>
    </Modal>

    <!-- Confirm Modal -->
    <ConfirmModal
      :is-open="!!confirmState"
      :title="confirmState?.title || 'Confirm'"
      :message="confirmState?.message"
      variant="danger"
      :loading="deleteBusy"
      @close="confirmState = null"
      @confirm="handleConfirmDelete"
    />
  </div>
</template>
