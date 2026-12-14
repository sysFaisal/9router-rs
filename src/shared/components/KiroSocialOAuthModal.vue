<!-- ponytail: port 1:1 dari 9router src/shared/components/KiroSocialOAuthModal.js. Init memuat authUrl dari GET /api/oauth/kiro/social-authorize tanpa membuka browser (user menyalin URL sendiri), lalu Connect POST /api/oauth/kiro/social-exchange dengan code+codeVerifier. Keduanya terdaftar di proxy.rs.rs. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  provider: { type: String, default: "google" },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const step = ref("input");
const authUrl = ref("");
const authData = ref(null);
const callbackUrl = ref("");
const error = ref(null);
const copied = ref(null);
const connecting = ref(false);

async function loadAuthorizeUrl() {
  step.value = "loading";
  error.value = null;
  try {
    const res = await fetch(`/api/oauth/kiro/social-authorize?provider=${encodeURIComponent(props.provider)}`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || !data.authUrl) {
      step.value = "error";
      error.value = data.error || `Failed to initialize ${providerName.value} authentication (${res.status})`;
      return;
    }
    authUrl.value = data.authUrl;
    authData.value = data;
    step.value = "input";
  } catch {
    step.value = "error";
    error.value = `Failed to initialize ${providerName.value} authentication`;
  }
}

watch(
  () => [props.isOpen, props.provider],
  ([open]) => {
    if (open) loadAuthorizeUrl();
  },
  { immediate: true },
);

const providerName = computed(() => (props.provider === "google" ? "Google" : "GitHub"));

// ponytail: salin authUrl memakai clipboard navigator lokal; tidak ada jaringan tambahan.
function copy(text, key) {
  if (navigator?.clipboard?.writeText) {
    navigator.clipboard.writeText(text).catch(() => {});
  }
  copied.value = key;
}

function handleClose() {
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

function extractCodeFromCallback(raw) {
  const text = String(raw || "").trim();
  if (!text) return "";
  try {
    const url = new URL(text);
    return url.searchParams.get("code") || "";
  } catch {
    const match = /[?&]code=([^&#\s]+)/.exec(text);
    return match ? decodeURIComponent(match[1]) : text;
  }
}

async function handleManualSubmit() {
  if (connecting.value) return;
  const raw = callbackUrl.value.trim();
  if (!raw) return;
  const code = extractCodeFromCallback(raw);
  const verifier = authData.value?.codeVerifier;
  if (!code) {
    error.value = "Could not find authorization code in the callback URL";
    step.value = "error";
    return;
  }
  if (!verifier) {
    // ponytail: tanpa codeVerifier dari authorize, exchange pasti gagal di server; tampilkan error lokal apa adanya, jangan kirim request karangan.
    error.value = "Missing codeVerifier — reopen this dialog to initialize authorization again.";
    step.value = "error";
    return;
  }
  connecting.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/kiro/social-exchange", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code, codeVerifier: verifier, provider: props.provider }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Connection failed (${res.status})`;
      step.value = "error";
      return;
    }
    step.value = "success";
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
  } catch {
    error.value = "Connection failed";
    step.value = "error";
  } finally {
    connecting.value = false;
  }
}
</script>

<template>
  <Modal :is-open="isOpen" :title="`Connect Kiro via ${providerName}`" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <div v-if="step === 'loading'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-brand-500/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-primary animate-spin">
            progress_activity
          </span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Initializing...</h3>
        <p class="text-sm text-text-muted">
          Setting up {{ providerName }} authentication
        </p>
      </div>

      <template v-else-if="step === 'input'">
        <div class="space-y-4">
          <div>
            <p class="text-sm font-medium mb-2">Step 1: Open this URL in your browser</p>
            <div class="flex gap-2">
              <Input :model-value="authUrl" readonly class-name="flex-1 font-mono text-xs" />
              <!-- ponytail: Copy authUrl dari social-authorize; user membuka URL sendiri di browser (tidak ada window.open dari modal). -->
              <Button
                variant="secondary"
                :icon="copied === 'auth_url' ? 'check' : 'content_copy'"
                :disabled="!authUrl"
                @click="copy(authUrl, 'auth_url')"
              >
                Copy
              </Button>
            </div>
          </div>

          <div>
            <p class="text-sm font-medium mb-2">Step 2: Paste the callback URL here</p>
            <p class="text-xs text-text-muted mb-2">
              After authorization, copy the full URL from your browser address bar.
            </p>
            <Input
              v-model="callbackUrl"
              placeholder="kiro://kiro.kiroAgent/authenticate-success?code=..."
              class-name="font-mono text-xs"
            />
          </div>
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
        </div>

        <div class="flex gap-2">
          <Button full-width :loading="connecting" :disabled="connecting" @click="handleManualSubmit">
            Connect
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </template>

      <div v-else-if="step === 'success'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-green-600">check_circle</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connected Successfully!</h3>
        <p class="text-sm text-text-muted mb-4">
          Your Kiro account via {{ providerName }} has been connected.
        </p>
        <Button full-width @click="handleClose">
          Done
        </Button>
      </div>

      <div v-else-if="step === 'error'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-red-600">error</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connection Failed</h3>
        <p class="text-sm text-red-600 mb-4">{{ error }}</p>
        <div class="flex gap-2">
          <Button variant="secondary" full-width @click="loadAuthorizeUrl">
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
