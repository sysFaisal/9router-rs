<!-- ponytail: port 1:1 dari 9router providers/components/AddCompatibleModal.js. Check/Create asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada sukses palsu); modal tetap bisa dibuka/ditutup dan form diisi. Select shared belum terport Vue -> <select> lokal setara. -->
<script setup>
import { computed, ref, watch } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";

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

// ponytail: validate/create API asal dibuat no-op visual.
function noop() {}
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
      <div v-if="config.hasApiType" class="flex flex-col gap-1.5">
        <label for="add-compatible-api-type" class="text-sm font-medium text-text-main">API Type</label>
        <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
        <select
          id="add-compatible-api-type"
          :value="formData.apiType"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="formData.apiType = $event.target.value"
        >
          <option v-for="o in API_TYPE_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
        </select>
      </div>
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
        <!-- ponytail: Check asal memanggil API validate; static preview -> disabled no-op. -->
        <Button variant="secondary" class-name="w-full sm:w-auto" disabled @click="noop">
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
      <div class="flex flex-col gap-2 sm:flex-row">
        <!-- ponytail: Create asal membuat node via API; static preview -> disabled no-op. -->
        <Button full-width disabled @click="noop">
          Create
        </Button>
        <Button variant="ghost" full-width @click="onClose">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
