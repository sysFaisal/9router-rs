<!-- ponytail: port 1:1 dari 9router src/shared/components/IFlowCookieModal.js. Authenticate POST /api/oauth/iflow/cookie (route terdaftar di proxy.rs.rs). Cookie hanya dikirim ke endpoint itu dan tidak pernah ditampilkan/dilog. -->
<script setup>
import { ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const cookie = ref("");
const loading = ref(false);
const error = ref(null);
const success = ref(false);

async function handleSubmit() {
  if (!cookie.value.trim()) {
    error.value = "Please paste your cookie";
    return;
  }
  if (loading.value) return;
  loading.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/iflow/cookie", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ cookie: cookie.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.success !== true) {
      error.value = data.error || `Authentication failed (${res.status})`;
      return;
    }
    success.value = true;
    props.onSuccess?.(data.connection);
    emit("success", data.connection);
  } catch {
    error.value = "Authentication failed";
  } finally {
    loading.value = false;
  }
}

function handleClose() {
  cookie.value = "";
  error.value = null;
  success.value = false;
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" title="iFlow Cookie Authentication" @close="handleClose">
    <div class="space-y-4">
      <div v-if="success" class="text-center py-8">
        <div class="text-6xl mb-4">✅</div>
        <p class="text-lg font-medium text-text-primary">Authentication Successful!</p>
        <p class="text-sm text-text-muted mt-2">Fresh API key obtained</p>
      </div>
      <template v-else>
        <div class="space-y-2">
          <p class="text-sm text-text-muted">
            To get a fresh API key, paste your browser cookie from
            <a
              href="https://platform.iflow.cn"
              target="_blank"
              rel="noopener noreferrer"
              class="text-primary hover:underline"
            >
              platform.iflow.cn
            </a>
          </p>
          <div class="bg-surface-secondary p-3 rounded-lg text-xs space-y-2">
            <p class="font-medium text-text-primary">How to get cookie:</p>
            <ol class="list-decimal list-inside space-y-1 text-text-muted">
              <li>Open platform.iflow.cn in your browser</li>
              <li>Login to your account</li>
              <li>Open DevTools (F12) → Application/Storage → Cookies</li>
              <li>Copy the entire cookie string (must include BXAuth)</li>
              <li>Paste it below</li>
            </ol>
          </div>
        </div>

        <div class="space-y-2">
          <label class="block text-sm font-medium text-text-primary" for="iflow-cookie">
            Cookie String
          </label>
          <textarea
            id="iflow-cookie"
            v-model="cookie"
            placeholder="BXAuth=xxx; ..."
            class="w-full px-3 py-2 bg-surface-secondary border border-border rounded-lg text-sm text-text-primary placeholder-text-muted focus:outline-none focus:ring-2 focus:ring-primary resize-none"
            rows="4"
            :disabled="loading"
          />
        </div>

        <div v-if="error" class="p-3 bg-error/10 border border-error/20 rounded-lg">
          <p class="text-sm text-error">{{ error }}</p>
        </div>

        <div class="flex gap-3 pt-2">
          <Button variant="secondary" full-width :disabled="loading" @click="handleClose">
            Cancel
          </Button>
          <Button full-width :loading="loading" :disabled="loading" @click="handleSubmit">
            Authenticate
          </Button>
        </div>
      </template>
    </div>
  </Modal>
</template>
