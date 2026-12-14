<!-- ponytail: port 1:1 dari 9router src/shared/components/CursorAuthModal.js. Auto-detect GET /api/oauth/cursor/auto-import dan Import POST /api/oauth/cursor/import (keduanya terdaftar di proxy.rs.rs). Token hanya dikirim ke endpoint tersebut dan tidak pernah ditampilkan/dilog. -->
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

async function runAutoDetect() {
  if (autoDetecting.value) return;
  error.value = null;
  autoDetecting.value = true;
  try {
    const res = await fetch("/api/oauth/cursor/auto-import", { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (data.found && data.accessToken && data.machineId) {
      accessToken.value = data.accessToken;
      machineId.value = String(data.machineId);
      if (data.refreshToken) refreshToken.value = String(data.refreshToken);
      if (data.dpopJwk) dpopJwk.value = data.dpopJwk;
      autoDetected.value = true;
      windowsManual.value = false;
    } else if (data.windowsManual) {
      windowsManual.value = true;
    } else {
      error.value = data.error || "Cursor IDE not detected. Please paste your tokens manually.";
      windowsManual.value = Boolean(data.windowsManual);
    }
  } catch {
    error.value = "Failed to auto-detect Cursor tokens";
  } finally {
    autoDetecting.value = false;
  }
}

function resetForm() {
  accessToken.value = "";
  machineId.value = "";
  refreshToken.value = "";
  dpopJwk.value = null;
  error.value = null;
  autoDetected.value = false;
  windowsManual.value = false;
}

async function handleImportToken() {
  if (!accessToken.value.trim()) {
    error.value = "Please enter an access token";
    return;
  }
  if (!machineId.value.trim()) {
    error.value = "Please enter a machine ID";
    return;
  }
  if (importing.value) return;
  importing.value = true;
  error.value = null;
  try {
    const body = { accessToken: accessToken.value.trim(), machineId: machineId.value.trim() };
    if (refreshToken.value.trim()) body.refreshToken = refreshToken.value.trim();
    if (dpopJwk.value) body.dpopJwk = dpopJwk.value;
    const res = await fetch("/api/oauth/cursor/import", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Import failed (${res.status})`;
      return;
    }
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
    resetForm();
    handleClose();
  } catch {
    error.value = "Import failed";
  } finally {
    importing.value = false;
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
          <Button variant="outline" full-width :loading="autoDetecting" :disabled="autoDetecting" @click="runAutoDetect">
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

        <div v-if="!autoDetected && !windowsManual && !error && !accessToken && !machineId" class="flex gap-2">
          <Button variant="secondary" full-width :loading="autoDetecting" :disabled="autoDetecting" @click="runAutoDetect">
            Auto-detect
          </Button>
        </div>

        <div class="flex gap-2">
          <Button full-width :loading="importing" :disabled="importing" @click="handleImportToken">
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
