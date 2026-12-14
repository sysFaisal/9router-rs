<!-- ponytail: port 1:1 dari 9router providers/[id]/BulkImportCodexModal.js. Import All POST /api/oauth/codex/bulk-import (route terdaftar di proxy.rs.rs). Token hanya dikirim ke endpoint itu dan tidak pernah ditampilkan/dilog. -->
<script setup>
import { ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  isOpen: { type: Boolean, required: true },
  onClose: { type: Function, required: true },
  onSuccess: { type: Function, default: undefined },
});

const PLACEHOLDER = `[
  {
    "accessToken": "eyJhbGc...",
    "refreshToken": "rt_...",
    "idToken": "eyJhbGc...",
    "email": "user@example.com"
  }
]`;

const jsonText = ref("");
const parseError = ref("");
const result = ref(null);
const submitting = ref(false);

function handleClose() {
  jsonText.value = "";
  parseError.value = "";
  result.value = null;
  props.onClose();
}

function normalizeToArray(parsed) {
  if (Array.isArray(parsed)) return parsed;
  if (parsed && typeof parsed === "object") {
    if (Array.isArray(parsed.accounts)) return parsed.accounts;
    return [parsed];
  }
  return null;
}

async function handleSubmit() {
  if (submitting.value) return;
  parseError.value = "";
  result.value = null;
  const trimmed = jsonText.value.trim();
  if (!trimmed) return;
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch (err) {
    parseError.value = `Invalid JSON: ${err.message}`;
    return;
  }
  const accounts = normalizeToArray(parsed);
  if (!accounts || accounts.length === 0) {
    parseError.value = "No accounts found in input";
    return;
  }
  submitting.value = true;
  try {
    const res = await fetch("/api/oauth/codex/bulk-import", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(accounts),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      parseError.value = data.error || `Import failed (${res.status})`;
      return;
    }
    result.value = data;
    if (data.failed === 0 && data.success > 0) props.onSuccess?.();
  } catch (err) {
    parseError.value = err?.message || "Import failed";
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <Modal :is-open="isOpen" title="Bulk Add Codex Accounts" @close="handleClose">
    <div class="flex flex-col gap-4">
      <p class="text-xs text-text-muted">
        Paste an array of codex account JSON objects. Each must include accessToken (and ideally refreshToken, idToken).
      </p>

      <textarea
        :value="jsonText"
        :placeholder="PLACEHOLDER"
        class="w-full rounded border border-accent/30 bg-sidebar p-2 text-sm font-mono resize-y min-h-[240px] focus:outline-none focus:ring-1 focus:ring-primary"
        @input="jsonText = $event.target.value"
      />

      <p v-if="parseError" class="text-xs text-red-500 break-words">{{ parseError }}</p>

      <div v-if="result" class="flex flex-col gap-2">
        <div :class="`text-sm font-medium ${result.failed > 0 ? 'text-amber-600 dark:text-amber-400' : 'text-green-600 dark:text-green-400'}`">
          ✓ {{ result.success }} added<span v-if="result.failed > 0">, ✗ {{ result.failed }} failed</span>
        </div>
      </div>

      <div v-if="result && (result.failed || 0) > 0" class="flex flex-col gap-2">
        <ul class="rounded border border-accent/20 bg-sidebar/50 p-2 text-xs font-mono max-h-40 overflow-y-auto">
          <li v-for="item in (result.results || []).filter((r) => !r.ok)" :key="item.index" class="text-red-700 dark:text-red-400">
            [{{ item.index }}] {{ item.error }}
          </li>
        </ul>
      </div>

      <div class="flex gap-2">
        <Button full-width :loading="submitting" :disabled="submitting || !jsonText.trim()" @click="handleSubmit">
          {{ submitting ? "Importing..." : "Import All" }}
        </Button>
        <Button variant="ghost" full-width :disabled="submitting" @click="handleClose">
          Close
        </Button>
      </div>
    </div>
  </Modal>
</template>
