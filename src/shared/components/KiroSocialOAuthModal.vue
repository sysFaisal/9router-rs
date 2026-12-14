<!-- ponytail: port 1:1 dari 9router src/shared/components/KiroSocialOAuthModal.js. Inisialisasi asal memuat authUrl dari API lalu membuka browser OAuth, dan Connect asal menukar code ke API — keduanya dibuat non-operasional di slice statis: tidak ada jaringan, tidak ada buka browser, tidak ada sukses palsu; langkah awal hanya tampilan statis dan callback URL hanya state lokal. -->
<script setup>
import { computed, ref } from "vue";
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

const providerName = computed(() => (props.provider === "google" ? "Google" : "GitHub"));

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

// ponytail: Connect asal menukar code dari callback URL ke API — dibuat disabled no-op di slice statis; handler tidak memanggil jaringan dan tidak menampilkan sukses palsu.
function handleManualSubmit() {
  if (!callbackUrl.value.trim()) return;
  error.value = null;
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
              <!-- ponytail: Copy authUrl saja (state lokal, tanpa jaringan); authUrl kosong di slice statis sehingga tombol disabled. -->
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

        <div class="flex gap-2">
          <!-- ponytail: Connect asal menukar code ke API — dibuat disabled no-op di slice statis; tidak ada sukses palsu. -->
          <Button full-width disabled @click="handleManualSubmit">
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
          <Button variant="secondary" full-width @click="step = 'input'">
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
