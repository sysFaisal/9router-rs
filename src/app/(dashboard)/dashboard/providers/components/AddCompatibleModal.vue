<!-- ponytail: port 1:1 dari 9router providers/components/AddCompatibleModal.js. Create POST /api/provider-nodes nyata; Check POST /api/provider-nodes/validate nyata (badan persis asal). apiKey hanya dikirim ke route validate lokal, tidak di-log. -->
<script setup>
import { computed, ref, watch } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Select from "@/shared/components/Select.vue";

const props = defineProps({
  variant: { type: String, required: true },
  isOpen: { type: Boolean, required: true },
  onClose: { type: Function, required: true },
  onCreated: { type: Function, required: true },
});

const VARIANT_CONFIG = {
  openai: {
    title: "Add OpenAI Compatible",
    type: "openai-compatible",
    defaultBaseUrl: "https://api.openai.com/v1",
    namePlaceholder: "OpenAI Compatible (Prod)",
    prefixPlaceholder: "oc-prod",
    baseUrlHint: "Use the base URL (ending in /v1) for your OpenAI-compatible API.",
    modelIdPlaceholder: "e.g. gpt-4, claude-3-opus",
    hasApiType: true,
  },
  anthropic: {
    title: "Add Anthropic Compatible",
    type: "anthropic-compatible",
    defaultBaseUrl: "https://api.anthropic.com/v1",
    namePlaceholder: "Anthropic Compatible (Prod)",
    prefixPlaceholder: "ac-prod",
    baseUrlHint: "Use the base URL (ending in /v1) for your Anthropic-compatible API. The system will append /messages.",
    modelIdPlaceholder: "e.g. claude-3-opus",
    hasApiType: false,
  },
};
const API_TYPE_OPTIONS = [
  { value: "chat", label: "Chat Completions" },
  { value: "responses", label: "Responses API" },
];

const config = computed(() => VARIANT_CONFIG[props.variant] || VARIANT_CONFIG.openai);
const initialFormData = () => ({
  name: "",
  ...(config.value.hasApiType ? { apiType: "chat" } : {}),
  baseUrl: config.value.defaultBaseUrl,
});

const formData = ref(initialFormData());
const checkKey = ref("");
const checkModelId = ref("");
const validationResult = ref(null);

watch(
  () => props.variant,
  () => {
    formData.value = initialFormData();
    checkKey.value = "";
    checkModelId.value = "";
    validationResult.value = null;
  },
);
watch(
  () => formData.value.apiType,
  () => {
    if (config.value.hasApiType) {
      formData.value = { ...formData.value, baseUrl: config.value.defaultBaseUrl };
    }
  },
);
watch(
  () => props.isOpen,
  (open) => {
    if (open && !config.value.hasApiType) {
      validationResult.value = null;
      checkKey.value = "";
      checkModelId.value = "";
    }
  },
);

const creating = ref(false);
const createError = ref("");
const validating = ref(false);
async function handleValidate() {
  validating.value = true;
  try {
    const res = await fetch("/api/provider-nodes/validate", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        baseUrl: formData.value.baseUrl,
        apiKey: checkKey.value,
        type: config.value.type,
        modelId: checkModelId.value.trim() || undefined,
      }),
    });
    validationResult.value = await res.json().catch(() => ({ valid: false, error: "Network error" }));
  } catch {
    validationResult.value = { valid: false, error: "Network error" };
  } finally {
    validating.value = false;
  }
}
async function handleCreate() {
  if (creating.value) return;
  const name = String(formData.value.name || "").trim();
  const prefix = String(formData.value.prefix || "").trim();
  const baseUrl = String(formData.value.baseUrl || "").trim();
  if (!name || !prefix || !baseUrl) {
    createError.value = "Name, prefix, and base URL are required.";
    return;
  }
  const body = { type: config.value.type, name, prefix };
  if (config.value.hasApiType) body.apiType = formData.value.apiType || "chat";
  body.baseUrl = baseUrl;
  creating.value = true;
  createError.value = "";
  try {
    const res = await fetch("/api/provider-nodes", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      let msg = "Tidak dapat terhubung ke server.";
      try {
        const data = await res.json();
        if (data && typeof data.error === "string" && data.error.trim()) msg = data.error;
      } catch {}
      createError.value = msg;
      return;
    }
    formData.value = initialFormData();
    checkKey.value = "";
    checkModelId.value = "";
    validationResult.value = null;
    props.onCreated();
  } catch {
    createError.value = "Tidak dapat terhubung ke server.";
  } finally {
    creating.value = false;
  }
}
</script>

<template>
  <Modal :is-open="isOpen" :title="config.title" @close="onClose">
    <div class="flex flex-col gap-4">
      <Input
        label="Name"
        :model-value="formData.name"
        :placeholder="config.namePlaceholder"
        hint="Required. A friendly label for this node."
        @update:model-value="formData.name = $event"
      />
      <Input
        label="Prefix"
        :model-value="formData.prefix"
        :placeholder="config.prefixPlaceholder"
        hint="Required. Used as the provider prefix for model IDs."
        @update:model-value="formData.prefix = $event"
      />
      <Select v-if="config.hasApiType" id="add-compatible-api-type" label="API Type" :options="API_TYPE_OPTIONS" :value="formData.apiType" @change="(v) => (formData.apiType = v)" />
      <Input
        label="Base URL"
        :model-value="formData.baseUrl"
        :placeholder="config.defaultBaseUrl"
        :hint="config.baseUrlHint"
        @update:model-value="formData.baseUrl = $event"
      />
      <Input
        label="API Key (for Check)"
        type="password"
        :model-value="checkKey"
        @update:model-value="checkKey = $event"
      />
      <Input
        label="Model ID (optional)"
        :model-value="checkModelId"
        :placeholder="config.modelIdPlaceholder"
        hint="If provider lacks /models endpoint, enter a model ID to validate via chat/completions instead."
        @update:model-value="checkModelId = $event"
      />
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
        <Button variant="secondary" class-name="w-full sm:w-auto" :loading="validating" :disabled="validating" @click="handleValidate">
          Check
        </Button>
        <template v-if="validationResult">
          <Badge v-if="validationResult.valid" variant="success">Valid</Badge>
          <span v-if="validationResult.valid && validationResult.method === 'chat'" class="text-sm text-text-muted">(via inference test)</span>
          <div v-if="!validationResult.valid" class="flex flex-col gap-1">
            <Badge variant="error">Invalid</Badge>
            <span v-if="validationResult.error" class="text-sm text-red-500">{{ validationResult.error }}</span>
          </div>
        </template>
      </div>
      <p v-if="createError" role="alert" class="text-sm text-red-700 dark:text-red-400">{{ createError }}</p>
      <div class="flex flex-col gap-2 sm:flex-row">
        <Button full-width :loading="creating" :disabled="creating" @click="handleCreate">
          Create
        </Button>
        <Button variant="ghost" full-width @click="onClose">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
