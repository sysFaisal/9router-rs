<!-- ponytail: port 1:1 dari 9router src/shared/components/XiaomiMimoAuthModal.js. Detect lokal GET /api/oauth/xiaomi-mimo/auto-import lalu import POST /api/oauth/xiaomi-mimo/api-key (keduanya terdaftar di proxy.rs.rs). Browser login tetap disabled: POST login/start hanya mengembalikan pageUrl path + cookie HttpOnly yang tidak dapat dibuka/dipolling aman dari browser (status kini fail-closed expired), jadi tidak ada window.open/polling/sesi palsu dibuat. -->
<script setup>
import { ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import { translate } from "@/i18n/runtime.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

// ponytail: daftar cluster adalah konstanta tampilan (id cocok upstream_base di login/start); tidak ada katalog cluster dari API.
const CLUSTERS = [
  { id: "cn", flag: "🇨🇳", name: "China (Mainland)", host: "mimo-server-cn" },
  { id: "sgp", flag: "🇸🇬", name: "Singapore", host: "mimo-server-sgp" },
  { id: "ams", flag: "🇪🇺", name: "Europe · Amsterdam", host: "mimo-server-ams" },
  { id: "ru", flag: "🇷🇺", name: "Russia", host: "mimo-server-ru" },
  { id: "in", flag: "🇮🇳", name: "India", host: "mimo-server-in" },
];

const phase = ref("not-found");
const detectResult = ref(null);
const existingConnection = ref(null);
const error = ref(null);
const showClusterModal = ref(false);
const sessBusy = ref(false);
const sessPolling = ref(false);
const sessError = ref(null);
const sessPageUrl = ref(null);
const sessRegion = ref("cn");

function handleClose() {
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

async function runDetect() {
  phase.value = "detecting";
  error.value = null;
  try {
    const res = await fetch("/api/oauth/xiaomi-mimo/auto-import", { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (data.found && data.apiKey) {
      detectResult.value = data;
      phase.value = "found";
    } else {
      phase.value = "not-found";
      if (data.error && res.ok) error.value = null;
    }
  } catch {
    phase.value = "not-found";
  }
}

watch(
  () => props.isOpen,
  (open) => {
    if (open) runDetect();
  },
  { immediate: true },
);

async function handleImportLocal() {
  if (!detectResult.value?.apiKey || sessBusy.value) return;
  sessBusy.value = true;
  error.value = null;
  phase.value = "importing";
  try {
    const body = { apiKey: detectResult.value.apiKey };
    if (detectResult.value.uid) body.uid = String(detectResult.value.uid);
    if (detectResult.value.baseUrl) body.baseUrl = String(detectResult.value.baseUrl);
    if (detectResult.value.mimoPassToken) body.mimoPassToken = String(detectResult.value.mimoPassToken);
    if (detectResult.value.mimoUserId) body.mimoUserId = String(detectResult.value.mimoUserId);
    if (detectResult.value.mimoCUserId) body.mimoCUserId = String(detectResult.value.mimoCUserId);
    const res = await fetch("/api/oauth/xiaomi-mimo/api-key", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Import failed (${res.status})`;
      phase.value = "found";
      return;
    }
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
    handleClose();
  } catch {
    error.value = "Import failed";
    phase.value = "found";
  } finally {
    sessBusy.value = false;
  }
}

// ponytail: tombol cluster tetap disabled (lihat komentar header). Handler ini hanya mencatat region pilihan, tanpa POST login/start, tanpa window.open, tanpa polling.
function startSessionLogin(region) {
  sessRegion.value = region;
  sessError.value = null;
}
</script>

<template>
  <Modal :is-open="isOpen" :title="translate('Connect Xiaomi MiMo')" size="lg" @close="handleClose">
    <div class="flex flex-col gap-3.5">
      <div v-if="phase === 'detecting'" class="text-center py-6">
        <div class="size-12 mx-auto mb-3 rounded-full bg-primary/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-2xl text-primary animate-spin">
            progress_activity
          </span>
        </div>
        <p class="text-sm text-text-muted">Reading local MiMo Desktop credentials...</p>
      </div>

      <div v-else-if="phase === 'importing'" class="text-center py-6">
        <div class="size-12 mx-auto mb-3 rounded-full bg-primary/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-2xl text-primary animate-spin">
            progress_activity
          </span>
        </div>
        <p class="text-sm font-medium">Connecting...</p>
      </div>

      <div v-else-if="phase === 'found' && detectResult" class="flex flex-col gap-3">
        <div class="flex items-center gap-1.5 text-xs font-semibold text-text-muted px-0.5">
          <span class="material-symbols-outlined text-primary text-sm">desktop_windows</span>
          <span>Desktop Plan · Local credentials</span>
        </div>

        <div v-if="existingConnection" class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
          <div class="flex gap-2.5 items-start">
            <span class="material-symbols-outlined text-blue-600 dark:text-blue-400 text-lg mt-0.5">
              check_circle
            </span>
            <div class="text-sm text-blue-800 dark:text-blue-200">
              <p class="font-medium">This account is already connected (no need to import again)</p>
              <p class="text-xs mt-0.5 opacity-80">
                UID: {{ detectResult.uid || "—" }} · Status: {{ existingConnection.testStatus === "active" ? "Active" : "Untested" }}
              </p>
            </div>
          </div>
        </div>
        <div v-else class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
          <div class="flex gap-2.5 items-start">
            <span class="material-symbols-outlined text-green-700 dark:text-green-400 text-lg mt-0.5">
              check_circle
            </span>
            <div class="text-sm text-green-800 dark:text-green-200">
              <p class="font-medium">Xiaomi MiMo Desktop credentials found!</p>
              <p class="text-xs mt-0.5 opacity-80">
                UID: {{ detectResult.uid || "—" }} · Source: {{ detectResult.source?.split(/[\/]/).pop() }}
              </p>
            </div>
          </div>
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-2.5 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-xs text-red-600 dark:text-red-400">{{ translate(error) }}</p>
        </div>

        <div class="flex gap-2">
          <Button variant="outline" full-width :loading="sessBusy" :disabled="sessBusy" @click="handleImportLocal">
            {{ existingConnection ? "Re-sync local credentials" : "Connect with local credentials" }}
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            {{ existingConnection ? "Close" : "Cancel" }}
          </Button>
        </div>

        <div class="relative my-1">
          <div class="absolute inset-0 flex items-center">
            <div class="w-full border-t border-border" />
          </div>
          <div class="relative flex justify-center text-xs text-text-muted">
            <span class="bg-surface px-2">or</span>
          </div>
        </div>

        <div class="bg-surface p-3 rounded-lg border border-border flex flex-col gap-2">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-1.5">
              <span class="material-symbols-outlined text-primary text-base">login</span>
              <span class="text-xs sm:text-sm font-semibold">Browser Login</span>
              <span class="text-[11px] text-text-muted">No Desktop required</span>
            </div>
            <span class="text-[11px] text-text-muted">Weekly quota</span>
          </div>
          <div v-if="sessPolling" class="flex flex-col gap-1.5">
            <Button variant="outline" size="sm" full-width disabled>
              Waiting for login...
            </Button>
            <!-- ponytail: disabled — login/start mengembalikan pageUrl path SPA + cookie HttpOnly; status kini fail-closed, jadi tidak ada jendela/polling yang dapat dijalankan aman dari browser. -->
            <Button v-if="sessPageUrl" variant="ghost" size="sm" full-width disabled>
              Reopen login window
            </Button>
          </div>
          <Button v-else variant="outline" size="sm" full-width :disabled="sessBusy" @click="showClusterModal = true">
            {{ sessBusy ? "Starting..." : "Choose cluster & sign in" }}
          </Button>
          <p v-if="sessError" class="text-[11px] text-red-500">{{ translate(sessError) }}</p>
        </div>
      </div>

      <div v-else-if="phase === 'not-found'" class="flex flex-col gap-3">
        <div class="bg-amber-50 dark:bg-amber-900/20 p-3 rounded-lg border border-amber-200 dark:border-amber-800">
          <div class="flex gap-2.5 items-start">
            <span class="material-symbols-outlined text-amber-700 dark:text-amber-400 text-lg mt-0.5">info</span>
            <div class="text-sm text-amber-800 dark:text-amber-200">
              <p class="font-medium">No local Desktop credentials found</p>
              <p class="text-xs mt-0.5 opacity-80">
                You can still sign in via browser — no Desktop client needed.
              </p>
            </div>
          </div>
        </div>

        <div class="bg-surface p-3 rounded-lg border border-border flex flex-col gap-2">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-1.5">
              <span class="material-symbols-outlined text-primary text-base">login</span>
              <span class="text-xs sm:text-sm font-semibold">Browser Login</span>
              <span class="text-[11px] text-text-muted">No Desktop required</span>
            </div>
            <span class="text-[11px] text-text-muted">Weekly quota</span>
          </div>
          <div v-if="sessPolling" class="flex flex-col gap-1.5">
            <Button variant="outline" size="sm" full-width disabled>
              Waiting for login...
            </Button>
            <!-- ponytail: disabled — login/start mengembalikan pageUrl path SPA + cookie HttpOnly; status kini fail-closed, jadi tidak ada jendela/polling yang dapat dijalankan aman dari browser. -->
            <Button v-if="sessPageUrl" variant="ghost" size="sm" full-width disabled>
              Reopen login window
            </Button>
          </div>
          <Button v-else variant="outline" size="sm" full-width :disabled="sessBusy" @click="showClusterModal = true">
            {{ sessBusy ? "Starting..." : "Choose cluster & sign in" }}
          </Button>
          <p v-if="sessError" class="text-[11px] text-red-500">{{ translate(sessError) }}</p>
        </div>

        <div class="mt-1">
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </div>

      <div v-if="showClusterModal" class="fixed inset-0 z-[60] flex items-center justify-center p-4 lg-scrim fade-in">
        <div role="dialog" aria-modal="true" aria-label="Select account cluster" tabindex="-1" class="relative w-full max-w-sm lg-glass-strong rounded-[28px] p-5 flex flex-col gap-3.5 lg-materialize">
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
              <span class="material-symbols-outlined text-primary text-lg">public</span>
              <h3 class="text-sm font-semibold">Select account cluster</h3>
            </div>
            <button
              type="button"
              aria-label="Close cluster selection"
              class="inline-flex size-8 items-center justify-center text-text-muted hover:text-text-primary rounded-full transition-colors cursor-pointer hover:bg-black/[0.04] dark:hover:bg-white/8"
              @click="showClusterModal = false"
            >
              <span class="material-symbols-outlined text-lg">close</span>
            </button>
          </div>

          <p class="text-xs text-text-muted">Choose the region cluster of your Xiaomi account:</p>

          <div class="flex flex-col gap-2">
            <!-- ponytail: disabled — pilih cluster tidak memanggil login/start dan tidak membuka browser; transport sesi (cookie jar + polling status) tidak tersedia aman di frontend ini. -->
            <button
              v-for="c in CLUSTERS"
              :key="c.id"
              type="button"
              disabled
              class="p-3 rounded-lg border border-border text-left flex items-start gap-3 opacity-60 cursor-not-allowed"
              @click="startSessionLogin(c.id)"
            >
              <span class="text-2xl mt-0.5">{{ c.flag }}</span>
              <div class="flex-1 min-w-0">
                <div class="text-sm font-semibold">{{ c.name }}</div>
                <div class="text-xs text-text-muted mt-0.5">{{ c.host }}</div>
              </div>
            </button>
          </div>

          <Button variant="ghost" size="sm" full-width @click="showClusterModal = false">
            Cancel
          </Button>
        </div>
      </div>
    </div>
  </Modal>
</template>
