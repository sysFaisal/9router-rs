<!-- ponytail: port 1:1 dari 9router cli-tools/components/MitmServerCard.js. Status/aksi nyata ke GET|POST|DELETE|PATCH /api/cli-tools/antigravity-mitm (backend branch); start tetap bisa gagal eksplisit dari manager (transport TLS belum ada) dan error ditampilkan apa adanya. apiKey tidak pernah di-log; sudoPassword hanya dikirim ke route MITM lokal. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";

// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.
// ponytail: static kosong; ganti dengan respons API asal saat endpoint area ini terport.
const DEFAULT_MITM_ROUTER_BASE = "http://localhost:20128";

// ponytail: data hanya dari props parent (ToolDetailClient fetch katalog nyata);
// bentuk kosong dipertahankan agar rantai null-safe tanpa data karangan.
const emptyStatus = { running: false, certExists: false, certTrusted: false, isWin: false, isAdmin: false, needsSudoPassword: false, hasCachedPassword: false, dnsStatus: {}, mitmRouterBaseUrl: "" };
const catalogApiKeys = [];

const props = defineProps({
  apiKeys: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
});

const emit = defineEmits(["statusChange"]);

const status = ref(null);
const loading = ref(false);
const showPasswordModal = ref(false);
const sudoPassword = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || catalogApiKeys[0]?.key);
const pendingAction = ref(null);
const modalError = ref(null);
const actionError = ref(null);
const mitmRouterBaseUrl = ref(DEFAULT_MITM_ROUTER_BASE);
const port443Conflict = ref(null);

async function fetchStatus() {
  try {
    const res = await fetch("/api/cli-tools/antigravity-mitm", { credentials: "same-origin" });
    if (!res.ok) throw new Error("status");
    const data = await res.json();
    status.value = data;
    if (data.mitmRouterBaseUrl) mitmRouterBaseUrl.value = data.mitmRouterBaseUrl;
    emit("statusChange", data);
  } catch {
    status.value = { running: false, certExists: false, certTrusted: false, isWin: false, isAdmin: true, needsSudoPassword: true, hasCachedPassword: false, dnsStatus: {}, mitmRouterBaseUrl: "" };
    emit("statusChange", status.value);
  }
}

onMounted(fetchStatus);

watch(
  () => props.apiKeys,
  (keys) => {
    if (keys?.length) selectedApiKey.value = keys[0].key;
  },
);

const isRunning = computed(() => status.value?.running);
const serverIsWindows = computed(() => status.value?.isWin === true);
const canRunWithoutPassword = computed(() => serverIsWindows.value || status.value?.hasCachedPassword || status.value?.needsSudoPassword === false);
const isAdmin = computed(() => status.value?.isAdmin !== false);
// ponytail: portan noPrivilege asal (state lokal; tidak memicu aksi apa pun di slice statis).
const noPrivilege = computed(() => !isAdmin.value && (serverIsWindows.value || (!status.value?.hasCachedPassword && status.value?.needsSudoPassword !== false)));

const headerSteps = computed(() => [
  { label: "Cert", ok: status.value?.certExists },
  { label: "Trusted", ok: status.value?.certTrusted },
  { label: "Server", ok: isRunning.value },
]);

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : props.apiKeys || []));

async function doAction(action, password, forceKillPort443 = false) {
  loading.value = true;
  actionError.value = null;
  try {
    let res;
    if (action === "trust-cert") {
      res = await fetch("/api/cli-tools/antigravity-mitm", {
        method: "PATCH", credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "trust-cert", sudoPassword: password }),
      });
    } else if (action === "start") {
      const keyToUse = selectedApiKey.value?.trim() || props.apiKeys?.[0]?.key || (!props.cloudEnabled ? "<API_KEY_FROM_DASHBOARD>" : null);
      res = await fetch("/api/cli-tools/antigravity-mitm", {
        method: "POST", credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          apiKey: keyToUse,
          sudoPassword: password,
          mitmRouterBaseUrl: mitmRouterBaseUrl.value.trim() || DEFAULT_MITM_ROUTER_BASE,
          forceKillPort443,
        }),
      });
    } else {
      res = await fetch("/api/cli-tools/antigravity-mitm", {
        method: "DELETE", credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ sudoPassword: password }),
      });
    }
    if (!res.ok) {
      const data = await res.json().catch(() => ({}));
      if (data.code === "PORT_443_BUSY" && data.portOwner) {
        showPasswordModal.value = false;
        port443Conflict.value = { owner: data.portOwner, password };
        return;
      }
      actionError.value = data.error || `Failed to ${action} MITM server`;
      return;
    }
    showPasswordModal.value = false;
    sudoPassword.value = "";
    port443Conflict.value = null;
    await fetchStatus();
  } catch (e) {
    actionError.value = e?.message || "Network error";
  } finally {
    loading.value = false;
    pendingAction.value = null;
  }
}

function handleAction(action) {
  actionError.value = null;
  if (!status.value) return;
  if (canRunWithoutPassword.value) {
    doAction(action, "");
  } else {
    pendingAction.value = action;
    showPasswordModal.value = true;
    modalError.value = null;
  }
}

function handleConfirmPassword() {
  if (!sudoPassword.value.trim()) {
    modalError.value = "Sudo password is required";
    return;
  }
  doAction(pendingAction.value, sudoPassword.value);
}

function handleKillAndStart() {
  doAction("start", port443Conflict.value?.password || "", true);
}

function closePasswordModal() {
  showPasswordModal.value = false;
  sudoPassword.value = "";
  modalError.value = null;
}

function closePortConflict() {
  port443Conflict.value = null;
  loading.value = false;
}

function onPasswordKeydown(event) {
  if (event.key === "Enter" && !loading.value) handleConfirmPassword();
}
</script>

<template>
  <Card padding="sm" class="border-primary/20 bg-primary/5">
    <div class="flex flex-col gap-3">
      <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <span class="material-symbols-outlined text-primary text-[20px]">security</span>
          <span class="font-semibold text-sm text-text-main">MITM Server</span>
          <Badge v-if="isRunning" variant="success" size="sm">Running</Badge>
          <Badge v-else variant="default" size="sm">Stopped</Badge>
        </div>
        <div class="flex flex-wrap items-center gap-1 text-xs text-text-muted" data-i18n-skip="true">
          <span v-for="step in headerSteps" :key="step.label" :class="`flex items-center gap-0.5 px-1.5 py-0.5 rounded ${step.ok ? 'text-green-700' : 'text-text-muted'}`">
            <span class="material-symbols-outlined text-[12px]">{{ step.ok ? "check_circle" : "cancel" }}</span>
            {{ step.label }}
          </span>
        </div>
      </div>

      <div class="px-2 py-2 rounded-lg bg-surface/50 border border-border/50 flex flex-col gap-2">
        <p class="text-[11px] text-text-muted leading-relaxed">
          <span class="font-medium text-text-main">Purpose:</span> Use Antigravity IDE &amp; GitHub Copilot → with ANY provider/model from 9Router
        </p>
        <p class="text-[11px] text-text-muted leading-relaxed">
          <span class="font-medium text-text-main">How it works:</span> Antigravity/Copilot IDE request → DNS redirect to localhost:443 → MITM proxy intercepts → 9Router → response to Antigravity/Copilot
        </p>
      </div>

      <div class="flex flex-col gap-2">
        <div class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">9Router Base URL</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <input
            v-model="mitmRouterBaseUrl"
            type="text"
            :placeholder="DEFAULT_MITM_ROUTER_BASE"
            :disabled="isRunning"
            class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 disabled:opacity-50"
          />
        </div>
        <div v-if="!isRunning" class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <input
            v-model="selectedApiKey"
            type="text"
            list="mitm-api-keys"
            :placeholder="cloudEnabled ? 'Enter or pick API key' : 'API key from Keys page (default)'"
            class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
          />
          <datalist v-if="effectiveApiKeys.length > 0" id="mitm-api-keys">
            <option v-for="key in effectiveApiKeys" :key="key.id" :value="key.key">{{ key.name || key.key }}</option>
          </datalist>
        </div>
      </div>

      <div class="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center" data-i18n-skip="true">
        <button
          v-if="status?.certExists && !status?.certTrusted"
          type="button"
          :disabled="loading"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-yellow-500/30 bg-yellow-500/10 px-4 py-2 text-xs font-medium text-yellow-700 transition-colors hover:bg-yellow-500/20 disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="handleAction('trust-cert')"
        >
          <span class="material-symbols-outlined text-[16px]">verified_user</span>
          Trust Cert
        </button>
        <button
          v-if="isRunning"
          type="button"
          :disabled="loading"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-2 text-xs font-medium text-red-500 transition-colors hover:bg-red-500/20 disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="handleAction('stop')"
        >
          <span class="material-symbols-outlined text-[16px]">stop_circle</span>
          Stop Server
        </button>
        <button
          v-else
          type="button"
          :disabled="loading"
          :title="serverIsWindows && !isAdmin ? 'Administrator required' : undefined"
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/30 bg-primary/10 px-4 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/20 disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="handleAction('start')"
        >
          <span class="material-symbols-outlined text-[16px]">play_circle</span>
          Start Server
        </button>
        <p v-if="isRunning" class="text-xs text-text-muted">Enable DNS per tool below to activate interception</p>
      </div>

      <div v-if="actionError" class="flex items-start gap-2 px-2 py-1.5 rounded text-xs bg-red-500/10 text-red-600 dark:text-red-400 border border-red-500/20">
        <span class="material-symbols-outlined text-[14px] mt-0.5 shrink-0">error</span>
        <span>{{ actionError }}</span>
      </div>

      <div v-if="serverIsWindows && !isAdmin" class="flex items-center gap-2 px-2 py-1.5 rounded text-xs bg-red-500/10 text-red-600 border border-red-500/20">
        <span class="material-symbols-outlined text-[14px]">shield_lock</span>
        <span>Administrator required — restart 9Router as Administrator to use MITM</span>
      </div>
    </div>
  </Card>

  <Modal :is-open="showPasswordModal" title="Sudo Password Required" size="sm" @close="closePasswordModal">
    <template #footer>
      <Button variant="ghost" size="sm" :disabled="loading" @click="closePasswordModal">Cancel</Button>
      <Button variant="primary" size="sm" :disabled="loading" @click="handleConfirmPassword">Confirm</Button>
    </template>
    <div class="flex flex-col gap-4">
      <div class="flex items-start gap-3 p-3 bg-amber-500/10 border border-amber-500/30 rounded-[12px]">
        <span aria-hidden="true" class="material-symbols-outlined text-amber-700 dark:text-amber-400 text-[20px]">warning</span>
        <p class="text-xs text-text-muted">Required for SSL certificate and server startup</p>
      </div>
      <Input
        v-model="sudoPassword"
        label="Sudo password"
        type="password"
        autocomplete="current-password"
        placeholder="Enter sudo password"
        @keydown="onPasswordKeydown"
      />
      <div v-if="modalError" role="alert" class="flex items-center gap-2 px-2 py-1.5 rounded text-xs bg-red-500/10 text-red-700 dark:text-red-400">
        <span aria-hidden="true" class="material-symbols-outlined text-[14px]">error</span>
        <span>{{ modalError }}</span>
      </div>
    </div>
  </Modal>

  <Modal :is-open="Boolean(port443Conflict)" title="Port 443 Already In Use" size="md" @close="closePortConflict">
    <template #footer>
      <Button variant="ghost" size="sm" :disabled="loading" @click="closePortConflict">Cancel</Button>
      <Button variant="primary" size="sm" :disabled="loading" @click="handleKillAndStart">Kill &amp; Start</Button>
    </template>
    <div class="flex items-start gap-3 p-3 bg-amber-500/10 border border-amber-500/30 rounded-[12px]">
      <span aria-hidden="true" class="material-symbols-outlined text-amber-700 dark:text-amber-400 text-[20px]">warning</span>
      <div class="flex flex-col gap-1 text-xs text-text-muted">
        <p>Port 443 is currently used by another process:</p>
        <p class="font-mono text-text-main" data-i18n-skip="true">
          {{ port443Conflict?.owner?.name }} (PID {{ port443Conflict?.owner?.pid }})
        </p>
        <p>Kill this process to start MITM Server?</p>
      </div>
    </div>
  </Modal>
</template>
