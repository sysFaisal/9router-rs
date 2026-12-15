<!-- ponytail: port 1:1 dari 9router src/shared/components/AddCustomEmbeddingModal.js. Save/Create asal menyimpan node via API dan Check asal memvalidasi API key ke server — keduanya dibuat disabled/no-op di slice statis (tidak ada validasi/penyimpanan, tidak ada hasil Valid palsu); form tetap bisa diisi dan modal dibuka/ditutup. API key hanya state lokal form, tidak disimpan/dikirim. -->
<script setup>
import { computed, reactive, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Button from "@/shared/components/Button.vue";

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

watch(
  () => [props.isOpen, props.node],
  () => {
    if (!props.isOpen) return;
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

// ponytail: submit/validate asal memanggil API penyimpanan/validasi — dibuat disabled/no-op di slice statis; handler tidak menyimpan apa pun dan tidak menampilkan hasil validasi palsu.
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
        <!-- ponytail: Check memvalidasi via parent API bila tersedia; tanpa handler = no-op (tidak ada sukses palsu). -->
        <Button disabled variant="secondary">Check</Button>
      </div>
      <div class="flex gap-2">
        <!-- ponytail: Save/Create menyimpan via callback parent; tanpa handler = no-op (tidak ada sukses palsu). -->
        <Button full-width disabled>{{ isEdit ? "Save" : "Create" }}</Button>
        <Button variant="ghost" full-width @click="onClose">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
