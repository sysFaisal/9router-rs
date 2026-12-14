<!-- ponytail: port 1:1 dari 9router cli-tools/components/MitmServerCard.js. baseUrl dari GET /api/settings nyata (fallback preview); apiKey tetap preview (settings tak punya field key aman). Status MITM hardcoded stopped (backend belum punya route MITM). Tombol Start/Stop/Trust Cert, konfirmasi sudo, dan Kill & Start fail-closed disabled/no-op (jangan spawn, jangan sukses palsu), sama seperti Leptos mitm.rs. -->
<script setup>
import { computed, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewStatus = { running: false, certExists: false, certTrusted: false, isWin: false, isAdmin: true, needsSudoPassword: true, hasCachedPassword: false, dnsStatus: {}, mitmRouterBaseUrl: "" };
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];
const DEFAULT_MITM_ROUTER_BASE = "http://localhost:20128";

const props = defineProps({
  apiKeys: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
});

const emit = defineEmits(["statusChange"]);

const status = ref(null);
const loading = ref(false);
const showPasswordModal = ref(false);
const sudoPassword = ref("");
const selectedApiKey = ref(props.apiKeys?.[0]?.key || previewApiKeys[0].key);
const pendingAction = ref(null);
const modalError = ref(null);
const actionError = ref(null);
const mitmRouterBaseUrl = ref(DEFAULT_MITM_ROUTER_BASE);
const port443Conflict = ref(null);

// ponytail: state preview lokal inert pengganti polling/fetchStatus asal; status dibaca dari previewStatus sekali.
status.value = { ...previewStatus };
if (previewStatus.mitmRouterBaseUrl) mitmRouterBaseUrl.value = previewStatus.mitmRouterBaseUrl;
emit("statusChange", status.value);

// ponytail: baseUrl dari GET /api/settings nyata; field key tidak diambil (tak ada di settings) — apiKey tetap preview.
onMounted(async () => {
  try {
    const res = await fetch("/api/settings", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    const base = typeof data?.mitmRouterBaseUrl === "string" ? data.mitmRouterBaseUrl : "";
    if (base) mitmRouterBaseUrl.value = base;
  } catch { /* pertahankan preview */ }
});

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

const effectiveApiKeys = computed(() => (props.apiKeys?.length ? props.apiKeys : previewApiKeys));

// ponytail: aksi MITM asal memanggil API + modal sudo (start/stop/trust-cert) — handler lokal no-op di slice statis.
function noopServerAction() {}

// ponytail: handler asal membuka modal sudo bila perlu kata sandi — di slice statis tidak membuka modal dan tidak memicu API.
function handleAction(action) {
  actionError.value = null;
  if (!status.value) return;
  pendingAction.value = action;
  if (canRunWithoutPassword.value || noPrivilege.value) {
    noopServerAction();
  } else {
    noopServerAction();
  }
}

// ponytail: konfirmasi sudo asal memanggil API MITM — disabled/no-op di slice statis.
function handleConfirmPassword() {
  if (!sudoPassword.value.trim()) {
    modalError.value = "Sudo password is required";
    return;
  }
  noopServerAction();
}

// ponytail: Kill & Start port 443 asal memanggil API MITM — disabled/no-op di slice statis.
function handleKillAndStart() {
  noopServerAction();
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
            :placeholder="cloudEnabled ? 'Enter or pick API key' : 'sk_9router (default)'"
            class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
          />
          <datalist v-if="effectiveApiKeys.length > 0" id="mitm-api-keys">
            <option v-for="key in effectiveApiKeys" :key="key.id" :value="key.key">{{ key.name || key.key }}</option>
          </datalist>
        </div>
      </div>

      <div class="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center" data-i18n-skip="true">
        <!-- ponytail: Trust Cert asal memanggil API MITM — disabled/no-op di slice statis. -->
        <button
          v-if="status?.certExists && !status?.certTrusted"
          type="button"
          disabled
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-yellow-500/30 bg-yellow-500/10 px-4 py-2 text-xs font-medium text-yellow-700 transition-colors hover:bg-yellow-500/20 disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="noopServerAction"
        >
          <span class="material-symbols-outlined text-[16px]">verified_user</span>
          Trust Cert
        </button>
        <!-- ponytail: Stop Server asal memanggil API MITM + sudo — disabled/no-op di slice statis. -->
        <button
          v-if="isRunning"
          type="button"
          disabled
          class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-red-500/30 bg-red-500/10 px-4 py-2 text-xs font-medium text-red-500 transition-colors hover:bg-red-500/20 disabled:opacity-50 sm:w-auto sm:py-1.5"
          @click="noopServerAction"
        >
          <span class="material-symbols-outlined text-[16px]">stop_circle</span>
          Stop Server
        </button>
        <!-- ponytail: Start Server asal memanggil API MITM + sudo — disabled/no-op di slice statis. -->
        <button
          v-else
          type="button"
          disabled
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
    <!-- ponytail: Modal sudo asal (Modal shared); Confirm asal memanggil API MITM — disabled/no-op di slice statis. -->
    <template #footer>
      <Button variant="ghost" size="sm" disabled @click="closePasswordModal">Cancel</Button>
      <Button variant="primary" size="sm" disabled @click="handleConfirmPassword">Confirm</Button>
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
    <!-- ponytail: Modal konflik port 443 asal (Modal shared); Kill & Start asal memanggil API MITM — disabled/no-op di slice statis. -->
    <template #footer>
      <Button variant="ghost" size="sm" disabled @click="closePortConflict">Cancel</Button>
      <Button variant="primary" size="sm" disabled @click="handleKillAndStart">Kill &amp; Start</Button>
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
