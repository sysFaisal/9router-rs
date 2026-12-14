<!-- ponytail: port 1:1 dari 9router src/shared/components/CursorAuthModal.js. Auto-detect asal membaca database Cursor IDE via API dan Import asal mengirim token ke API — keduanya dibuat non-operasional di slice statis: tidak ada jaringan, tidak ada import/auto-detect, tidak ada sukses palsu; form hanya state lokal dan token tidak disimpan/dikirim. -->
<script setup>
import { ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const accessToken = ref("");
const machineId = ref("");
const refreshToken = ref("");
const dpopJwk = ref(null);
const error = ref(null);
const importing = ref(false);
const autoDetecting = ref(false);
const autoDetected = ref(false);
const windowsManual = ref(false);

function handleClose() {
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: auto-detect asal membaca token dari database Cursor IDE via API — dibuat no-op di slice statis; tidak ada jaringan dan tidak ada token yang diisi otomatis.
function runAutoDetect() {
  error.value = null;
}

// ponytail: import asal mengirim accessToken/machineId ke API — dibuat disabled no-op di slice statis; handler tidak mengirim token dan tidak menampilkan sukses palsu.
function handleImportToken() {
  if (!accessToken.value.trim()) {
    error.value = "Please enter an access token";
    return;
  }
  if (!machineId.value.trim()) {
    error.value = "Please enter a machine ID";
    return;
  }
}
</script>

<template>
  <Modal :is-open="isOpen" title="Connect Cursor IDE" @close="handleClose">
    <div class="flex flex-col gap-4">
      <div v-if="autoDetecting" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-primary/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-primary animate-spin">
            progress_activity
          </span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Auto-detecting tokens...</h3>
        <p class="text-sm text-text-muted">
          Reading from Cursor IDE database
        </p>
      </div>

      <template v-else>
        <div v-if="autoDetected" class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-green-600 dark:text-green-400">check_circle</span>
            <p class="text-sm text-green-800 dark:text-green-200">
              Tokens auto-detected from Cursor IDE successfully!
            </p>
          </div>
        </div>

        <div v-if="windowsManual" class="bg-amber-50 dark:bg-amber-900/20 p-3 rounded-lg border border-amber-200 dark:border-amber-800 flex flex-col gap-2">
          <div class="flex gap-2 items-center">
            <span class="material-symbols-outlined text-amber-600 dark:text-amber-400">info</span>
            <p class="text-sm font-medium text-amber-800 dark:text-amber-200">
              Could not read Cursor database automatically.
            </p>
          </div>
          <p class="text-xs text-amber-600 dark:text-amber-300">
            Make sure Cursor IDE has been opened at least once, then click <strong>Retry</strong>. If the problem persists, paste your tokens manually below.
          </p>
          <!-- ponytail: Retry asal menjalankan auto-detect via API — dibuat disabled no-op di slice statis. -->
          <Button variant="outline" full-width disabled @click="runAutoDetect">
            Retry
          </Button>
        </div>

        <div v-if="!autoDetected && !windowsManual && !error" class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">info</span>
            <p class="text-sm text-blue-800 dark:text-blue-200">
              Cursor IDE not detected. Please paste your tokens manually.
            </p>
          </div>
        </div>

        <div>
          <label class="block text-sm font-medium mb-2" for="cursor-access-token">
            Access Token <span class="text-red-500">*</span>
          </label>
          <textarea
            id="cursor-access-token"
            v-model="accessToken"
            placeholder="Access token will be auto-filled..."
            rows="3"
            class="w-full px-3 py-2 text-sm font-mono border border-border rounded-lg bg-background focus:outline-none focus:border-primary resize-none"
          />
        </div>

        <div>
          <label class="block text-sm font-medium mb-2" for="cursor-machine-id">
            Machine ID <span class="text-red-500">*</span>
          </label>
          <Input
            id="cursor-machine-id"
            v-model="machineId"
            placeholder="Machine ID will be auto-filled..."
            class-name="font-mono text-sm"
          />
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
        </div>

        <div class="flex gap-2">
          <!-- ponytail: Import Token asal mengirim token ke API — dibuat disabled no-op di slice statis; tidak ada sukses palsu. -->
          <Button full-width disabled @click="handleImportToken">
            {{ importing ? "Importing..." : "Import Token" }}
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </template>
    </div>
  </Modal>
</template>
