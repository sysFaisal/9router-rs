<!-- ponytail: port 1:1 dari 9router providers/[id]/BulkImportCodexModal.js. Import asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada token yang disimpan, tidak ada sukses palsu); hanya parse error lokal + buka/tutup modal. -->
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

// ponytail: import API asal dibuat no-op visual; validasi JSON lokal dipertahankan untuk menampilkan error parse.
function handleSubmit() {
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
  // ponytail: tidak ada import jaringan/token disimpan; hasil tidak ditampilkan sebagai sukses.
  result.value = null;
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

      <div class="flex gap-2">
        <!-- ponytail: Import All asal memanggil API bulk-import; static preview -> disabled no-op. -->
        <Button full-width disabled>
          Import All
        </Button>
        <Button variant="ghost" full-width @click="handleClose">
          Close
        </Button>
      </div>
    </div>
  </Modal>
</template>
