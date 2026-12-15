<!-- ponytail: port 1:1 dari 9router providers/[id]/EditCompatibleNodeModal.js. Check/Save asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada sukses palsu); form tetap bisa diisi dan modal dibuka/ditutup. Select shared belum terport Vue -> <select> lokal setara. -->
<script setup>
import { ref, watch } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  isOpen: { type: Boolean, required: true },
  node: { type: Object, default: null },
  onSave: { type: Function, required: true },
  onClose: { type: Function, required: true },
  isAnthropic: { type: Boolean, default: false },
});

const apiTypeOptions = [
  { value: "chat", label: "Chat Completions" },
  { value: "responses", label: "Responses API" },
];

const formData = ref({ name: "", prefix: "", apiType: "chat", baseUrl: "https://api.openai.com/v1" });
const checkKey = ref("");
const checkModelId = ref("");
const validationResult = ref(null);

watch(
  () => props.node,
  (node) => {
    if (node) {
      formData.value = {
        name: node.name || "",
        prefix: node.prefix || "",
        apiType: node.apiType || "chat",
        baseUrl: node.baseUrl || (props.isAnthropic ? "https://api.anthropic.com/v1" : "https://api.openai.com/v1"),
      };
    }
  },
  { immediate: true },
);

const validating = ref(false);
const saving = ref(false);
const saveError = ref("");
async function handleCheck() {
  if (validating.value) return;
  validating.value = true; validationResult.value = null;
  try {
    const res = await fetch("/api/provider-nodes/validate", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ baseUrl: formData.value.baseUrl, apiKey: checkKey.value, type: props.isAnthropic ? "anthropic-compatible" : "openai-compatible", modelId: checkModelId.value.trim() || undefined }) });
    const data = await res.json().catch(() => ({}));
    validationResult.value = data.valid ? "success" : "failed";
  } catch { validationResult.value = "failed"; }
  finally { validating.value = false; }
}
async function handleSave() {
  if (saving.value) return;
  saving.value = true; saveError.value = "";
  try {
    const payload = { name: formData.value.name, prefix: formData.value.prefix, baseUrl: formData.value.baseUrl };
    if (!props.isAnthropic) payload.apiType = formData.value.apiType;
    await props.onSave(payload);
  } catch (err) { saveError.value = err?.message || "Save failed"; }
  finally { saving.value = false; }
}
</script>

<template>
  <Modal v-if="node" :is-open="isOpen" :title="`Edit ${isAnthropic ? 'Anthropic' : 'OpenAI'} Compatible`" @close="onClose">
    <div class="flex flex-col gap-4">
      <Input
        label="Name"
        :model-value="formData.name"
        :placeholder="`${isAnthropic ? 'Anthropic' : 'OpenAI'} Compatible (Prod)`"
        hint="Required. A friendly label for this node."
        @update:model-value="formData.name = $event"
      />
      <Input
        label="Prefix"
        :model-value="formData.prefix"
        :placeholder="isAnthropic ? 'ac-prod' : 'oc-prod'"
        hint="Required. Used as the provider prefix for model IDs."
        @update:model-value="formData.prefix = $event"
      />
      <div v-if="!isAnthropic" class="flex flex-col gap-1.5">
        <label for="edit-compatible-api-type" class="text-sm font-medium text-text-main">API Type</label>
        <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
        <select
          id="edit-compatible-api-type"
          :value="formData.apiType"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="formData.apiType = $event.target.value"
        >
          <option v-for="o in apiTypeOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
        </select>
      </div>
      <Input
        label="Base URL"
        :model-value="formData.baseUrl"
        :placeholder="isAnthropic ? 'https://api.anthropic.com/v1' : 'https://api.openai.com/v1'"
        :hint="`Use the base URL (ending in /v1) for your ${isAnthropic ? 'Anthropic' : 'OpenAI'}-compatible API.`"
        @update:model-value="formData.baseUrl = $event"
      />
      <div class="flex gap-2">
        <Input
          label="API Key (for Check)"
          type="password"
          :model-value="checkKey"
          class-name="flex-1"
          @update:model-value="checkKey = $event"
        />
        <div class="pt-6">
          <!-- ponytail: Check memanggil POST /api/provider-nodes/validate nyata; error ditampilkan apa adanya. -->
          <Button variant="secondary" :disabled="validating" @click="handleCheck">
            Check
          </Button>
        </div>
      </div>
      <Input
        label="Model ID (optional)"
        :model-value="checkModelId"
        placeholder="e.g. my-model-id"
        hint="If provider lacks /models endpoint, enter a model ID to validate via chat/completions instead."
        @update:model-value="checkModelId = $event"
      />
      <Badge v-if="validationResult" :variant="validationResult === 'success' ? 'success' : 'error'">
        {{ validationResult === "success" ? "Valid" : "Invalid" }}
      </Badge>
      <div class="flex gap-2">
        <!-- ponytail: Save memperbarui node via API parent; error ditampilkan apa adanya. -->
        <p v-if="saveError" class="text-xs text-red-500 break-words">{{ saveError }}</p>
        <Button full-width :disabled="saving" @click="handleSave">
          {{ saving ? "Saving..." : "Save" }}
        </Button>
        <Button variant="ghost" full-width @click="onClose">
          Cancel
        </Button>
      </div>
    </div>
  </Modal>
</template>
