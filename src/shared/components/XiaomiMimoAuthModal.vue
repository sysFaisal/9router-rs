<!-- ponytail: port 1:1 dari 9router src/shared/components/XiaomiMimoAuthModal.js. Detect/import lokal dan login browser server-side asal memanggil API, membuka jendela login, dan polling status — semuanya dibuat non-operasional di slice statis: tidak ada jaringan, tidak ada buka browser, tidak ada polling, tidak ada sukses palsu; daftar cluster hanya konstanta tampilan dan state hanya lokal. -->
<script setup>
import { ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import { translate } from "@/i18n/runtime.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewClusters = [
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

// ponytail: import lokal asal mengirim kredensial desktop ke API — dibuat disabled no-op di slice statis; tidak ada jaringan dan tidak ada sukses palsu.
function handleImportLocal() {
  if (!detectResult.value?.apiKey) return;
  error.value = null;
}

// ponytail: login server-side asal memulai sesi, membuka jendela browser, lalu polling status — dibuat no-op di slice statis; tombol cluster disabled dan tidak membuka browser.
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
          <!-- ponytail: Connect lokal asal mengirim kredensial ke API — dibuat disabled no-op di slice statis. -->
          <Button variant="outline" full-width disabled @click="handleImportLocal">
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
            <!-- ponytail: Reopen login asal membuka jendela browser login — dibuat disabled no-op di slice statis (tidak ada polling/buka browser). -->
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
            <!-- ponytail: Reopen login asal membuka jendela browser login — dibuat disabled no-op di slice statis (tidak ada polling/buka browser). -->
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
              class="text-text-muted hover:text-text-primary p-2 rounded-full transition-colors cursor-pointer"
              @click="showClusterModal = false"
            >
              <span class="material-symbols-outlined text-lg">close</span>
            </button>
          </div>

          <p class="text-xs text-text-muted">Choose the region cluster of your Xiaomi account:</p>

          <div class="flex flex-col gap-2">
            <!-- ponytail: pilih cluster asal memulai login server-side + membuka browser — dibuat disabled no-op di slice statis; daftar cluster dari previewClusters lokal. -->
            <button
              v-for="c in previewClusters"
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
