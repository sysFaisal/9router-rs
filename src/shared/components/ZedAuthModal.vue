<!-- ponytail: port 1:1 dari 9router src/shared/components/ZedAuthModal.js — auto-import GET /api/oauth/zed/auto-import, browser flow GET start-proxy+authorize, popup, POST register-session, GET poll-status loop, manual POST exchange, IDE session POST import. Tokens only sent to backend endpoints, never logged/rendered. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const phase = ref("booting");
const ideSession = ref(null);
const authData = ref(null);
const callbackUrl = ref("");
const error = ref(null);
const busy = ref(false);

const { copied, copy } = useCopyToClipboard();

let popupRef = null;
let opened = false;
let pollAborted = false;
const flowRef = { proxyStarted: false, stopSent: false };

const title = computed(() => `Connect ${props.providerInfo?.name || "Zed"}`);
const showBrowserUi = computed(() => phase.value === "browser" || phase.value === "error" || phase.value === "ide-found");

function stopOwnedProxy() {
  if (flowRef.proxyStarted && !flowRef.stopSent) {
    flowRef.stopSent = true;
    fetch("/api/oauth/zed/stop-proxy", { credentials: "same-origin" }).catch(() => {});
  }
}

function finishSuccess() {
  phase.value = "success";
  props.onSuccess?.();
  emit("success");
  setTimeout(() => {
    props.onClose?.();
    emit("update:isOpen", false);
    emit("close");
  }, 600);
}

async function importIdeSession(session) {
  if (!session?.accessToken || !session?.userId || busy.value) return;
  busy.value = true;
  error.value = null;
  phase.value = "importing";
  try {
    const res = await fetch("/api/oauth/zed/import", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        accessToken: session.accessToken,
        userId: session.userId,
        ...(session.systemId ? { systemId: session.systemId } : {}),
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || "Import failed");
    stopOwnedProxy();
    finishSuccess();
  } catch (err) {
    error.value = err.message || "Import failed";
    phase.value = "ide-found";
  } finally {
    busy.value = false;
  }
}

async function startBrowserFlow() {
  error.value = null;
  authData.value = null;
  callbackUrl.value = "";
  flowRef.proxyStarted = false;
  flowRef.stopSent = false;
  pollAborted = false;

  try {
    const startRes = await fetch("/api/oauth/zed/start-proxy", { credentials: "same-origin" });
    const startData = await startRes.json().catch(() => ({}));
    if (!startRes.ok || !startData.success || !startData.callbackUrl) {
      throw new Error(startData.reason || startData.error || "Failed to start Zed callback server");
    }
    flowRef.proxyStarted = true;
    flowRef.stopSent = false;
    if (!props.isOpen) {
      stopOwnedProxy();
      return;
    }

    const authorizeUrl = new URL("/api/oauth/zed/authorize", window.location.origin);
    authorizeUrl.searchParams.set("redirect_uri", startData.callbackUrl);
    const authRes = await fetch(authorizeUrl, { credentials: "same-origin" });
    const nextAuth = await authRes.json().catch(() => ({}));
    if (!authRes.ok) {
      stopOwnedProxy();
      throw new Error(nextAuth.error || "Failed to start Zed authorization");
    }
    if (!props.isOpen) {
      stopOwnedProxy();
      return;
    }

    const regBody = { state: nextAuth.state };
    if (nextAuth.codeVerifier) regBody.codeVerifier = nextAuth.codeVerifier;
    if (nextAuth.systemId) regBody.systemId = nextAuth.systemId;
    const regRes = await fetch("/api/oauth/zed/register-session", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(regBody),
    });
    let regData = null;
    try {
      regData = await regRes.json();
    } catch {
      regData = null;
    }
    if (!regRes.ok || regData?.success === false) {
      stopOwnedProxy();
      throw new Error(regData?.error || "Failed to register Zed login session");
    }
    if (!props.isOpen) return;

    authData.value = nextAuth;
    if (phase.value !== "ide-found" && phase.value !== "importing") phase.value = "browser";
    popupRef = window.open(nextAuth.authUrl, "oauth_popup_zed", "width=600,height=700");
  } catch (err) {
    if (!props.isOpen) return;
    error.value = err.message || "Failed to start Zed authorization";
    if (phase.value !== "ide-found") phase.value = "browser";
  }
}

// Open: detect IDE session (auto-import if found), always start browser flow as fallback.
async function runBoot() {
  phase.value = "booting";
  ideSession.value = null;
  authData.value = null;
  callbackUrl.value = "";
  error.value = null;
  busy.value = false;
  pollAborted = false;
  flowRef.proxyStarted = false;
  flowRef.stopSent = false;

  const browserPromise = startBrowserFlow();

  try {
    const res = await fetch("/api/oauth/zed/auto-import", {
      credentials: "same-origin",
      signal: typeof AbortSignal !== "undefined" && AbortSignal.timeout ? AbortSignal.timeout(12000) : undefined,
    });
    const data = await res.json().catch(() => ({}));
    if (!props.isOpen) return;

    if (data.found && data.accessToken && data.userId) {
      const session = {
        accessToken: data.accessToken,
        userId: String(data.userId),
        systemId: data.systemId || "",
      };
      ideSession.value = session;
      await importIdeSession(session);
      return;
    }
  } catch {
    // Fall through to browser UI
  }

  if (!props.isOpen) return;
  await browserPromise;
  if (props.isOpen && phase.value === "booting") phase.value = "browser";
}

watch(
  () => props.isOpen,
  (open) => {
    if (!open) return;
    if (opened) return;
    opened = true;
    runBoot();
  },
  { immediate: true },
);

// Cleanup on close
watch(
  () => props.isOpen,
  (open) => {
    if (open) return;
    opened = false;
    pollAborted = true;
    stopOwnedProxy();
    flowRef.proxyStarted = false;
    flowRef.stopSent = false;
    if (popupRef && !popupRef.closed) {
      try {
        popupRef.close();
      } catch {
        // ignore
      }
    }
  },
);

// Poll proxy until browser OAuth completes
watch([authData, phase], (_sources, _prev, onCleanup) => {
  if (!authData.value?.state) return;
  if (phase.value === "importing" || phase.value === "success") return;

  let cancelled = false;
  let attempts = 0;
  const MAX_ATTEMPTS = 200;

  const tick = async () => {
    if (cancelled || pollAborted || !props.isOpen) return;
    attempts += 1;
    try {
      const res = await fetch(`/api/oauth/zed/poll-status?state=${encodeURIComponent(authData.value.state)}`, {
        credentials: "same-origin",
      });
      const data = await res.json().catch(() => ({}));
      if (cancelled || pollAborted) return;
      if (data.status === "done") {
        pollAborted = true;
        stopOwnedProxy();
        finishSuccess();
        return;
      }
      if (data.status === "error") {
        pollAborted = true;
        error.value = data.error || "Authentication failed";
        phase.value = "error";
        return;
      }
    } catch {
      // keep polling
    }
    if (attempts >= MAX_ATTEMPTS) {
      error.value = "Authentication timeout";
      phase.value = "error";
      return;
    }
    setTimeout(tick, 1500);
  };

  const timer = setTimeout(tick, 1500);
  onCleanup(() => {
    cancelled = true;
    clearTimeout(timer);
  });
});

async function handleManualCallback() {
  const input = callbackUrl.value.trim();
  if (!input || busy.value) return;
  busy.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/zed/exchange", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code: input,
        state: authData.value?.state,
        ...(authData.value?.redirectUri ? { redirectUri: authData.value.redirectUri } : {}),
        ...(authData.value?.codeVerifier ? { codeVerifier: authData.value.codeVerifier } : {}),
        ...(authData.value?.systemId ? { systemId: authData.value.systemId } : {}),
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || "Exchange failed");
    pollAborted = true;
    stopOwnedProxy();
    finishSuccess();
  } catch (err) {
    error.value = err.message || "Exchange failed";
    phase.value = "error";
  } finally {
    busy.value = false;
  }
}

function handleClose() {
  pollAborted = true;
  stopOwnedProxy();
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" :title="title" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <div v-if="phase === 'booting' || phase === 'importing'" class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
        <span class="material-symbols-outlined text-base text-primary animate-spin">
          progress_activity
        </span>
        <span class="text-sm">
          {{ phase === "importing" ? "Importing session from Zed IDE…" : "Detecting Zed IDE session…" }}
        </span>
      </div>

      <div v-if="phase === 'ide-found' && ideSession" class="space-y-3">
        <div class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-green-600 dark:text-green-400">
              check_circle
            </span>
            <p class="text-sm text-green-800 dark:text-green-200">
              Zed IDE session detected (user {{ ideSession.userId }}). Import failed — retry or use browser sign-in below.
            </p>
          </div>
        </div>
        <Button full-width :disabled="busy" @click="importIdeSession(ideSession)">
          {{ busy ? "Importing…" : "Import from Zed IDE" }}
        </Button>
      </div>

      <div v-if="phase === 'success'" class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800 text-sm text-green-800 dark:text-green-200">
        Connected successfully.
      </div>

      <template v-if="showBrowserUi">
        <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
          <span class="material-symbols-outlined text-base text-primary animate-spin">
            progress_activity
          </span>
          <span class="text-sm">Waiting for popup authorization…</span>
        </div>

        <div class="flex items-center gap-3 my-1">
          <div class="flex-1 h-px bg-border" />
          <span class="text-xs text-text-muted uppercase tracking-wider">
            Or paste callback URL manually
          </span>
          <div class="flex-1 h-px bg-border" />
        </div>

        <div class="space-y-4">
          <div>
            <p class="text-sm font-medium mb-2">Step 1: Open this URL in your browser</p>
            <div class="flex gap-2">
              <Input
                :model-value="authData?.authUrl || ''"
                readonly
                class-name="flex-1 font-mono text-xs"
              />
              <Button
                variant="secondary"
                :icon="copied === 'auth_url' ? 'check' : 'content_copy'"
                :disabled="!authData?.authUrl"
                @click="copy(authData?.authUrl, 'auth_url')"
              >
                Copy
              </Button>
            </div>
          </div>

          <div>
            <p class="text-sm font-medium mb-2">Step 2: Paste the callback URL here</p>
            <p class="text-xs text-text-muted mb-2">
              After authorization, copy the full URL from your browser (or the local callback page).
            </p>
            <Input
              v-model="callbackUrl"
              placeholder="http://127.0.0.1:.../?user_id=...&access_token=..."
              class-name="font-mono text-xs"
            />
          </div>
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
        </div>

        <div class="flex gap-2">
          <Button full-width :disabled="busy || !callbackUrl.trim() || !authData" @click="handleManualCallback">
            {{ busy ? "Connecting…" : "Connect" }}
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </template>
    </div>
  </Modal>
</template>
