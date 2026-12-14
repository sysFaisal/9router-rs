<!-- ponytail: port 1:1 dari 9router src/shared/components/OAuthModal.js dalam bentuk Vue statis. Semua flow OAuth asal — proxy callback, device code, polling, exchange token, paste-token, manual callback, stop-proxy, dan penyimpanan sesi — dibuat non-operasional di slice statis: tidak ada jaringan, tidak ada polling, tidak ada buka browser OAuth, tidak ada token/cookie/kredensial disimpan, tidak ada sukses palsu; status hanya state lokal inert sesuai keadaan awal asal dan data hanya dari props. -->
<script setup>
import { computed, ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// Providers using the dynamic-port local callback proxy.
// Browser OAuth: popup → auto callback → auto exchange → poll-status.
const PROXY_OAUTH_PROVIDERS = new Set(["trae", "windsurf", "zed", "google-ai-plan"]);

// Providers offering a paste-token fallback (import-token flow).
// UX warns if the IDE (which issues the token) is not installed.
const PASTE_TOKEN_PROVIDERS = {
  trae: {
    label: "Cloud-IDE-JWT",
    instructions:
      "Sign in at trae.ai (or solo.trae.ai), open DevTools → Network, copy the Cloud-IDE-JWT token from any request's Authorization header (~14-day lifetime).",
    placeholder: "Paste Cloud-IDE-JWT here...",
    ideName: "Trae",
    ideOptional: true, // token can be grabbed from DevTools without the IDE
  },
  windsurf: {
    label: "Windsurf API key",
    instructions:
      "In the Windsurf/VS Code IDE, run the \"Windsurf: Provide Auth Token\" command, then copy the displayed sk-ws-... key.",
    placeholder: "Paste sk-ws-... key here...",
    ideName: "Windsurf",
    ideOptional: false,
  },
};

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  provider: { type: String, default: undefined },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
  /** Extra metadata passed to /authorize and /exchange (e.g. gitlab clientId/baseUrl) */
  oauthMeta: { type: Object, default: undefined },
  /** Optional Kiro IDC config for AWS IAM Identity Center device flow */
  idcConfig: {
    type: Object,
    default: undefined,
  },
  /** When set, the OAuth result refreshes this existing connection instead of adding one */
  reconnectConnectionId: { type: String, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const step = ref("waiting"); // waiting | input | success | error
const authData = ref(null);
const callbackUrl = ref("");
const error = ref(null);
const isDeviceCode = ref(false);
const deviceData = ref(null);
const polling = ref(false);
// trae/windsurf: choose between browser OAuth (proxy) and paste-token (import)
const authMode = ref("browser"); // "browser" | "paste-token"
const pasteToken = ref("");
const ideStatus = ref(null);
// ponytail: isLocalhost/placeholderUrl asal membaca window.location.origin untuk callback — di slice statis hanya string contoh lokal, tanpa membuka OAuth.
const isLocalhost = ref(false);
const placeholderUrl = ref("/callback?code=...");

const { copied, copy } = useCopyToClipboard();

const isXaiProvider = computed(() => props.provider === "xai");
const isKimchiProvider = computed(() => props.provider === "kimchi");
const deviceLoginUrl = computed(() => deviceData.value?.verification_uri_complete || deviceData.value?.verification_uri || "");
const modalTitle = computed(() =>
  props.reconnectConnectionId
    ? `Reconnect ${props.providerInfo?.name}`
    : isXaiProvider.value
      ? "Connect Grok Build OAuth"
      : `Connect ${props.providerInfo?.name}`,
);
const manualPlaceholder = computed(() =>
  isXaiProvider.value
    ? "http://127.0.0.1:56121/callback?code=... or copied code"
    : isKimchiProvider.value
      ? `${placeholderUrl.value.replace("code=...", "token=...")} or copied token`
      : placeholderUrl.value,
);

// ponytail: startOAuthFlow asal menjalankan authorize/proxy/device-code/polling dan membuka popup OAuth — dibuat no-op di slice statis; tidak ada jaringan, tidak ada buka browser, tidak ada sukses palsu.
function startOAuthFlow() {
  error.value = null;
}

// ponytail: handleManualSubmit asal menukar callback URL/paste-token/code ke API asal — dibuat disabled no-op di slice statis; handler tidak mengirim kredensial dan tidak menampilkan sukses palsu.
function handleManualSubmit() {
  if (authMode.value === "paste-token" ? !pasteToken.value.trim() : !callbackUrl.value.trim()) return;
  error.value = null;
}

// ponytail: stop-proxy asal memanggil API saat modal ditutup — dibuat no-op di slice statis; proxy sesi asal tidak pernah dijalankan.
function stopOwnedProxy() {}

function handleClose() {
  stopOwnedProxy();
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: tombol mode browser asal memulai ulang proxy flow asal — dibuat no-op di slice statis; hanya mengganti state lokal inert.
function setBrowserMode() {
  authMode.value = "browser";
  error.value = null;
  step.value = "waiting";
}

function setPasteTokenMode() {
  authMode.value = "paste-token";
  error.value = null;
  step.value = "input";
}
</script>

<template>
  <Modal v-if="provider && providerInfo" :is-open="isOpen" :title="modalTitle" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <!-- Proxy OAuth (trae/windsurf/zed): browser flow; paste-token only when configured -->
      <template v-if="PROXY_OAUTH_PROVIDERS.has(provider) && (step === 'waiting' || step === 'input' || step === 'error')">
        <template v-if="PASTE_TOKEN_PROVIDERS[provider]">
          <div class="flex gap-2">
            <!-- ponytail: tombol Sign in with browser asal memulai proxy OAuth asal — dibuat no-op di slice statis; hanya mengganti state lokal. -->
            <button
              type="button"
              :class="`flex-1 rounded-lg border px-3 py-2 text-sm transition-colors ${authMode === 'browser' ? 'border-primary bg-primary/10 text-primary' : 'border-border text-text-muted hover:text-primary'}`"
              @click="setBrowserMode"
            >
              🌐 Sign in with browser
            </button>
            <button
              type="button"
              :class="`flex-1 rounded-lg border px-3 py-2 text-sm transition-colors ${authMode === 'paste-token' ? 'border-primary bg-primary/10 text-primary' : 'border-border text-text-muted hover:text-primary'}`"
              @click="setPasteTokenMode"
            >
              🔑 Paste token
            </button>
          </div>
        </template>

        <template v-if="authMode === 'browser'">
          <template v-if="step === 'waiting'">
            <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
              <span class="material-symbols-outlined text-base text-primary animate-spin">progress_activity</span>
              <span class="text-sm">Waiting for browser authorization…</span>
            </div>
          </template>
          <template v-if="step === 'input'">
            <div class="space-y-3">
              <p class="text-sm text-text-muted">
                Popup was blocked. After authorizing in the browser, paste the full callback URL here:
              </p>
              <Input
                v-model="callbackUrl"
                placeholder="http://127.0.0.1:.../callback?..."
                class-name="font-mono text-xs"
              />
              <div class="flex gap-2">
                <!-- ponytail: Connect asal menukar callback URL ke API asal — dibuat disabled no-op di slice statis; tidak ada sukses palsu. -->
                <Button full-width disabled @click="handleManualSubmit">Connect</Button>
                <Button variant="ghost" full-width @click="handleClose">Cancel</Button>
              </div>
            </div>
          </template>
        </template>

        <template v-if="authMode === 'paste-token' && PASTE_TOKEN_PROVIDERS[provider]">
          <div class="space-y-3">
            <div
              v-if="ideStatus && !ideStatus.installed"
              :class="`px-3 py-2 rounded-lg text-sm ${PASTE_TOKEN_PROVIDERS[provider].ideOptional ? 'bg-blue-500/10 text-blue-700 dark:text-blue-300' : 'bg-yellow-500/10 text-yellow-600 dark:text-yellow-300'}`"
            >
              {{ PASTE_TOKEN_PROVIDERS[provider].ideName }} IDE not detected.
              <template v-if="PASTE_TOKEN_PROVIDERS[provider].ideOptional">
                You can still grab the token from DevTools.
              </template>
              <template v-else>
                Install {{ PASTE_TOKEN_PROVIDERS[provider].ideName }} IDE to get the token, or use "Sign in with browser".
              </template>
            </div>
            <p class="text-sm text-text-muted">{{ PASTE_TOKEN_PROVIDERS[provider].instructions }}</p>
            <Input
              v-model="pasteToken"
              :placeholder="PASTE_TOKEN_PROVIDERS[provider].placeholder"
              class-name="font-mono text-xs"
            />
            <div class="flex gap-2">
              <!-- ponytail: Connect paste-token asal mengirim token ke API asal — dibuat disabled no-op di slice statis; tidak ada sukses palsu dan token tidak disimpan. -->
              <Button full-width disabled @click="handleManualSubmit">Connect</Button>
              <Button variant="ghost" full-width @click="handleClose">Cancel</Button>
            </div>
          </div>
        </template>
      </template>

      <!-- Waiting + Manual Input combined (non-device-code, non-proxy) -->
      <template v-if="(step === 'waiting' || step === 'input') && !isDeviceCode && !PROXY_OAUTH_PROVIDERS.has(provider)">
        <!-- Option A: Auto via popup -->
        <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
          <span class="material-symbols-outlined text-base text-primary animate-spin">
            progress_activity
          </span>
          <span class="text-sm">
            {{ isXaiProvider ? "Waiting for Grok Build OAuth…" : "Waiting for popup authorization…" }}
          </span>
        </div>

        <!-- Divider -->
        <div class="flex items-center gap-3 my-1">
          <div class="flex-1 h-px bg-border" />
          <span class="text-xs text-text-muted uppercase tracking-wider">Or paste callback URL manually</span>
          <div class="flex-1 h-px bg-border" />
        </div>

        <!-- Option B: Manual paste -->
        <div class="space-y-4">
          <div>
            <p class="text-sm font-medium mb-2">
              Step 1: Open this {{ isXaiProvider ? "Grok Build OAuth URL" : "URL" }} in your browser
            </p>
            <div class="flex gap-2">
              <Input :model-value="authData?.authUrl || ''" readonly class-name="flex-1 font-mono text-xs" />
              <!-- ponytail: Copy authUrl asal memakai useCopyToClipboard — di slice statis authUrl kosong (tanpa authorize asal) sehingga tombol disabled. -->
              <Button variant="secondary" :icon="copied === 'auth_url' ? 'check' : 'content_copy'" :disabled="!authData?.authUrl" @click="copy(authData?.authUrl, 'auth_url')">
                Copy
              </Button>
            </div>
          </div>

          <div>
            <p class="text-sm font-medium mb-2">
              Step 2: Paste the {{ provider === 'xai' ? "callback URL or copied code" : isKimchiProvider ? "callback URL or copied token" : "callback URL" }} here
            </p>
            <p class="text-xs text-text-muted mb-2">
              <template v-if="provider === 'xai'">
                If xAI shows a code instead of redirecting, paste that code here.
              </template>
              <template v-else-if="isKimchiProvider">
                After authorization, copy the full callback URL or token from your browser.
              </template>
              <template v-else>
                After authorization, copy the full URL from your browser.
              </template>
            </p>
            <Input
              v-model="callbackUrl"
              :placeholder="manualPlaceholder"
              class-name="font-mono text-xs"
            />
          </div>
        </div>

        <div class="flex gap-2">
          <!-- ponytail: Connect asal menukar callback URL/code ke API asal — dibuat disabled no-op di slice statis; tidak ada sukses palsu. -->
          <Button full-width disabled @click="handleManualSubmit">
            Connect
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </template>

      <!-- Device Code Flow - Waiting -->
      <template v-if="step === 'waiting' && isDeviceCode && deviceData">
        <div class="text-center py-4">
          <p class="text-sm text-text-muted mb-4">
            Visit the login URL below and authorize:
          </p>
          <div class="bg-sidebar p-4 rounded-lg mb-4">
            <p class="text-xs text-text-muted mb-1">Login URL</p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-sm break-all">{{ deviceLoginUrl }}</code>
              <Button
                size="sm"
                variant="ghost"
                :icon="copied === 'login_url' ? 'check' : 'content_copy'"
                :disabled="!deviceLoginUrl"
                @click="copy(deviceLoginUrl, 'login_url')"
              />
              <!-- ponytail: Open asal membuka device verification URL asal di browser — dibuat disabled no-op di slice statis; deviceData kosong sehingga URL tidak tersedia. -->
              <Button
                size="sm"
                variant="ghost"
                icon="open_in_new"
                :disabled="!deviceLoginUrl"
                @click="() => {}"
              >
                Open
              </Button>
            </div>
          </div>
          <div v-if="deviceData.user_code" class="bg-primary/10 p-4 rounded-lg">
            <p class="text-xs text-text-muted mb-1">Your Code</p>
            <div class="flex items-center justify-center gap-2">
              <p class="text-2xl font-mono font-bold text-primary">{{ deviceData.user_code }}</p>
              <Button
                size="sm"
                variant="ghost"
                :icon="copied === 'user_code' ? 'check' : 'content_copy'"
                @click="copy(deviceData.user_code, 'user_code')"
              />
            </div>
          </div>
        </div>
        <div v-if="polling" class="flex items-center justify-center gap-2 text-sm text-text-muted">
          <span class="material-symbols-outlined animate-spin">progress_activity</span>
          Waiting for authorization...
        </div>
      </template>

      <!-- Success Step -->
      <div v-if="step === 'success'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-green-600">check_circle</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connected Successfully!</h3>
        <p class="text-sm text-text-muted mb-4">
          Your {{ providerInfo.name }} account has been connected.
        </p>
        <Button full-width @click="handleClose">
          Done
        </Button>
      </div>

      <!-- Error Step -->
      <div v-if="step === 'error'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-red-600">error</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connection Failed</h3>
        <p class="text-sm text-red-600 mb-4">{{ error }}</p>
        <div class="flex gap-2">
          <!-- ponytail: Try Again asal memulai ulang flow OAuth asal — dibuat no-op di slice statis; tidak menjalankan authorize/polling. -->
          <Button variant="secondary" full-width @click="startOAuthFlow">
            Try Again
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </div>
    </div>
  </Modal>
</template>
