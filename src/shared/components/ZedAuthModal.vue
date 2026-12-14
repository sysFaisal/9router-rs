<!-- ponytail: port 1:1 dari 9router src/shared/components/ZedAuthModal.js. Auto-import GET /api/oauth/zed/auto-import dan import sesi/manual callback POST /api/oauth/zed/import (keduanya terdaftar di proxy.rs.rs, callback manual diparse menjadi accessToken+userId lokal). Alur popup browser/polling tidak di-wire: tidak ada window.open/polling dari modal ini. Token hanya dikirim ke endpoint tersebut. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const phase = ref("browser");
const ideSession = ref(null);
const authData = ref(null);
const callbackUrl = ref("");
const error = ref(null);
const busy = ref(false);
const copied = ref(null);

const title = computed(() => `Connect ${props.providerInfo?.name || "Zed"}`);
const showBrowserUi = computed(() => phase.value === "browser" || phase.value === "error" || phase.value === "ide-found");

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

async function postZedImport(accessToken, userId, systemId) {
  const body = { accessToken: String(accessToken).trim(), userId: String(userId).trim() };
  if (systemId) body.systemId = String(systemId).trim();
  const res = await fetch("/api/oauth/zed/import", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  return { res, data };
}

async function importIdeSession(session) {
  if (!session?.accessToken || !session?.userId || busy.value) return;
  busy.value = true;
  error.value = null;
  phase.value = "importing";
  try {
    const { res, data } = await postZedImport(session.accessToken, session.userId, session.systemId);
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Import failed (${res.status})`;
      phase.value = "ide-found";
      return;
    }
    phase.value = "success";
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
  } catch {
    error.value = "Import failed";
    phase.value = "ide-found";
  } finally {
    busy.value = false;
  }
}

async function runAutoImport() {
  phase.value = "booting";
  error.value = null;
  try {
    const res = await fetch("/api/oauth/zed/auto-import", { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (data.found && data.accessToken && data.userId) {
      ideSession.value = data;
      phase.value = "ide-found";
    } else {
      phase.value = "browser";
      if (data.error) error.value = null;
    }
  } catch {
    phase.value = "browser";
  }
}

watch(
  () => props.isOpen,
  (open) => {
    if (open) runAutoImport();
  },
  { immediate: true },
);

function parseCallbackParams(raw) {
  const text = String(raw || "").trim();
  if (!text) return {};
  let urlText = text;
  if (!/^https?:\/\//i.test(urlText)) urlText = `http://localhost/${urlText.replace(/^\?/, "")}`;
  try {
    const url = new URL(urlText);
    return {
      accessToken: url.searchParams.get("access_token") || url.searchParams.get("accessToken") || "",
      userId: url.searchParams.get("user_id") || url.searchParams.get("userId") || "",
    };
  } catch {
    const out = {};
    for (const m of text.matchAll(/[?&](access_token|accessToken|user_id|userId)=([^&#\s]+)/g)) {
      out[m[1].startsWith("access") ? "accessToken" : "userId"] = decodeURIComponent(m[2]);
    }
    return out;
  }
}

async function handleManualCallback() {
  if (busy.value) return;
  const { accessToken, userId } = parseCallbackParams(callbackUrl.value);
  if (!accessToken || !userId) {
    error.value = "Callback URL must contain access_token and user_id";
    phase.value = "error";
    return;
  }
  busy.value = true;
  error.value = null;
  try {
    const { res, data } = await postZedImport(accessToken, userId);
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Connect failed (${res.status})`;
      phase.value = "error";
      return;
    }
    phase.value = "success";
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
  } catch {
    error.value = "Connect failed";
    phase.value = "error";
  } finally {
    busy.value = false;
  }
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
        <Button full-width :loading="busy" :disabled="busy" @click="importIdeSession(ideSession)">
          {{ busy ? "Importing…" : "Import from Zed IDE" }}
        </Button>
      </div>

      <div v-if="phase === 'success'" class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800 text-sm text-green-800 dark:text-green-200">
        Connected successfully.
      </div>

      <template v-if="showBrowserUi">
        <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
          <span class="material-symbols-outlined text-base text-primary">info</span>
          <span class="text-sm">Sign in to Zed in your browser, then paste the callback URL below.</span>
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
              <!-- ponytail: Copy authUrl saja; authUrl kosong selama authorize belum dimuat sehingga tombol disabled sampai ada URL. -->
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
          <Button full-width :loading="busy" :disabled="busy" @click="handleManualCallback">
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
