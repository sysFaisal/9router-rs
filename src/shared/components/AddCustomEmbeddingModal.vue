<!-- ponytail: port 1:1 dari 9router src/shared/components/AddCustomEmbeddingModal.js. Save/Create POST /api/provider-nodes (PUT /{id} saat edit), Check POST /api/provider-nodes/validate; emit hanya setelah ok. -->
<script setup>
import { computed, reactive, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";

const DEFAULT_BASE_URL = "https://api.openai.com/v1";

// Dual-mode modal: edit when `node` provided, add otherwise
const props = defineProps({
  isOpen: { type: Boolean, default: false },
  node: { type: Object, default: null },
});

const emit = defineEmits(["close", "created", "saved", "update:isOpen"]);

const isEdit = computed(() => !!props.node);

const formData = reactive({
  name: "",
  prefix: "",
  baseUrl: DEFAULT_BASE_URL,
});
const checkKey = ref("");
const checkModelId = ref("");
const submitting = ref(false);
const validating = ref(false);
const validationResult = ref(null);
const submitError = ref("");

watch(
  () => [props.isOpen, props.node],
  () => {
    if (!props.isOpen) return;
    validationResult.value = null;
    submitError.value = "";
    checkKey.value = "";
    checkModelId.value = "";
    if (props.node) {
      formData.name = props.node.name || "";
      formData.prefix = props.node.prefix || "";
      formData.baseUrl = props.node.baseUrl || DEFAULT_BASE_URL;
    } else {
      formData.name = "";
      formData.prefix = "";
      formData.baseUrl = DEFAULT_BASE_URL;
    }
  },
  { immediate: true },
);

async function handleSubmit() {
  if (!formData.name.trim() || !formData.prefix.trim() || !formData.baseUrl.trim() || submitting.value) return;
  submitting.value = true;
  submitError.value = "";
  try {
    const url = isEdit.value ? `/api/provider-nodes/${props.node.id}` : "/api/provider-nodes";
    const payload = { name: formData.name, prefix: formData.prefix, baseUrl: formData.baseUrl };
    if (!isEdit.value) payload.type = "custom-embedding";
    const res = await fetch(url, { method: isEdit.value ? "PUT" : "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data?.error || `HTTP ${res.status}`);
    if (isEdit.value) emit("saved", data.node);
    else emit("created", data.node);
    onClose();
  } catch (e) {
    submitError.value = e?.message || "Failed to save custom embedding node";
  } finally {
    submitting.value = false;
  }
}

async function handleValidate() {
  validating.value = true;
  try {
    const res = await fetch("/api/provider-nodes/validate", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ baseUrl: formData.baseUrl, apiKey: checkKey.value, type: "custom-embedding", modelId: checkModelId.value.trim() || undefined }),
    });
    validationResult.value = await res.json().catch(() => ({ valid: false, error: `HTTP ${res.status}` }));
  } catch {
    validationResult.value = { valid: false, error: "Network error" };
  } finally {
    validating.value = false;
  }
}

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" :title="isEdit ? 'Edit Custom Embedding' : 'Add Custom Embedding'" @close="onClose">
    <div class="flex flex-col gap-4">
      <Input
        v-model="formData.name"
        label="Name"
        placeholder="Voyage AI"
        hint="Required. A friendly label for this embedding provider."
      />
      <Input
        v-model="formData.prefix"
        label="Prefix"
        placeholder="voyage"
        hint="Required. Used as the provider prefix for model IDs (e.g. voyage/voyage-3)."
      />
      <Input
        v-model="formData.baseUrl"
        label="Base URL"
        placeholder="https://api.voyageai.com/v1"
        hint="Most embedding APIs are OpenAI-compatible: Voyage, Cohere, Jina, Mistral, Together..."
      />
      <Input
        v-model="checkKey"
        label="API Key (for Check)"
        type="password"
        autocomplete="off"
      />
      <Input
        v-model="checkModelId"
        label="Model ID (for Check)"
        placeholder="e.g. voyage-3, embed-english-v3.0, text-embedding-3-small"
        hint="Required for validation. Will send a test embeddings request."
      />
      <div class="flex items-center gap-3">
        <Button :disabled="!checkKey || !checkModelId.trim() || validating || !formData.baseUrl.trim()" variant="secondary" @click="handleValidate">{{ validating ? "Checking..." : "Check" }}</Button>
        <template v-if="validationResult">
          <template v-if="validationResult.valid">
            <Badge variant="success">Valid</Badge>
            <span v-if="validationResult.dimensions" class="text-sm text-text-muted">{{ validationResult.dimensions }} dims</span>
          </template>
          <div v-else class="flex flex-col gap-1">
            <Badge variant="error">Invalid</Badge>
            <span v-if="validationResult.error" class="text-sm text-red-500">{{ validationResult.error }}</span>
          </div>
        </template>
      </div>
      <p v-if="submitError" class="text-sm text-red-500">{{ submitError }}</p>
      <div class="flex gap-2">
        <Button full-width :disabled="!formData.name.trim() || !formData.prefix.trim() || !formData.baseUrl.trim() || submitting" @click="handleSubmit">{{ submitting ? (isEdit ? "Saving..." : "Creating...") : (isEdit ? "Save" : "Create") }}</Button>
        <Button variant="ghost" full-width @click="onClose">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
