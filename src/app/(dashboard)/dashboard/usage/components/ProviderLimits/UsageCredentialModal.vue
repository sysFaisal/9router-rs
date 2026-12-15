<!-- ponytail: port 1:1 dari 9router ProviderLimits/UsageCredentialModal.js. Save PUT /api/providers/{id} dengan providerSpecificData gabungan (field kosong write-only tidak dikirim); error ditampilkan, tidak ada sukses palsu. -->
<script setup>
import { ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

// Provider-declared extra credential for quota reads (registry `usageCredential`).
// Write-only by design: stored values never come back from the server, so leaving
// a field empty keeps whatever is already saved for that key. The parent mounts
// this only while the dialog is open, so state starts blank on every opening.

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  connection: { type: Object, default: null },
  credential: { type: Object, default: null },
});

const emit = defineEmits(["close", "saved"]);

const values = ref({});
const saving = ref(false);
const error = ref(null);

function resetValues() {
  const initial = {};
  for (const field of props.credential?.fields || []) initial[field.key] = "";
  values.value = initial;
  error.value = null;
  saving.value = false;
}

watch(
  () => props.isOpen,
  (open) => {
    if (open) resetValues();
  },
  { immediate: true },
);

async function handleSave() {
  if (!props.connection?.id || saving.value) return;
  const fields = props.credential?.fields || [];
  const providerSpecificData = {};
  for (const field of fields) {
    const value = (values.value[field.key] || "").trim();
    if (!value) {
      if (field.required) {
        error.value = `${field.label} is required.`;
        return;
      }
      continue;
    }
    providerSpecificData[field.key] = value;
  }
  if (Object.keys(providerSpecificData).length === 0) {
    error.value = "Enter a value to save.";
    return;
  }
  // Write-only: field kosong tidak dikirim (nilai tersimpan di server dipertahankan).
  // Merge di atas providerSpecificData koneksi yang ada agar key lain tak terhapus server-side.
  const merged = { ...(props.connection.providerSpecificData || {}), ...providerSpecificData };
  error.value = null;
  saving.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(props.connection.id)}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ providerSpecificData: merged }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || data.message || `Failed to save (${res.status})`);
  } catch (e) {
    error.value = e?.message || "Failed to save credential";
    return;
  } finally {
    saving.value = false;
  }
  emit("saved");
  emit("close");
}

function onClose() {
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" :title="credential?.title || 'Credential'" size="sm" @close="onClose">
    <div class="space-y-3">
      <p v-if="credential?.prompt" class="text-xs leading-relaxed text-text-muted">{{ credential.prompt }}</p>
      <Input
        v-for="field in credential?.fields || []"
        :key="field.key"
        :label="field.label"
        :type="field.secret ? 'password' : 'text'"
        :placeholder="field.placeholder"
        :hint="field.hint"
        :model-value="values[field.key] || ''"
        autocomplete="off"
        spellcheck="false"
        :disabled="saving"
        :required="field.required"
        @update:model-value="(v) => { values[field.key] = v; }"
      />
      <p v-if="error" class="text-xs text-red-500">{{ error }}</p>
      <a
        v-if="credential?.helpUrl"
        :href="credential.helpUrl"
        target="_blank"
        rel="noopener noreferrer"
        class="inline-flex items-center gap-1 text-xs text-primary hover:underline"
      >
        {{ credential.helpLabel || "Where to get this key" }}
        <span class="material-symbols-outlined text-[14px]">open_in_new</span>
      </a>
    </div>
    <template #footer>
      <Button variant="ghost" :disabled="saving" @click="onClose">Cancel</Button>
      <Button :loading="saving" @click="handleSave">Save</Button>
    </template>
  </Modal>
</template>
