<!-- ponytail: port 1:1 dari 9router src/shared/components/ZedAuthModal.js. Auto-import, browser OAuth via proxy lokal, polling status, dan import/exchange sesi asal semuanya memanggil API/membuka popup — dibuat non-operasional di slice statis: tidak ada jaringan, tidak ada polling, tidak ada buka browser, tidak ada sukses palsu; form hanya state lokal. -->
<script setup>
import { computed, ref } from "vue";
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

// ponytail: salin authUrl asal memakai useCopyToClipboard — di slice statis tanpa jaringan; clipboard hanya dari navigator lokal bila tersedia.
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

// ponytail: import sesi IDE asal mengirim token ke API — dibuat disabled no-op di slice statis; tidak ada jaringan dan tidak ada sukses palsu.
function importIdeSession(session) {
  if (!session?.accessToken || !session?.userId) return;
  error.value = null;
}

// ponytail: Connect asal menukar callback URL ke API — dibuat disabled no-op di slice statis; handler tidak memanggil jaringan dan tidak menampilkan sukses palsu.
function handleManualCallback() {
  if (!callbackUrl.value.trim()) return;
  error.value = null;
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
        <!-- ponytail: Import dari Zed IDE asal mengirim sesi ke API — dibuat disabled no-op di slice statis. -->
        <Button full-width disabled @click="importIdeSession(ideSession)">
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
              <!-- ponytail: Copy authUrl saja (state lokal, tanpa jaringan); authUrl kosong di slice statis sehingga tombol disabled. -->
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
          <!-- ponytail: Connect asal menukar callback URL ke API — dibuat disabled no-op di slice statis; tidak ada sukses palsu. -->
          <Button full-width disabled @click="handleManualCallback">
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
