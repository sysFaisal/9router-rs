<!-- ponytail: port 1:1 dari 9router providers/[id]/AddCustomModelModal.js. Test/Save asal memanggil API -> lokal no-op (tidak ada fetch, tidak ada sukses palsu); modal hanya bisa dibuka/ditutup dan form diisi. Select shared belum terport Vue -> <select> lokal setara. -->
<script setup>
import { computed, ref, watch } from "vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";

const props = defineProps({
  isOpen: { type: Boolean, required: true },
  providerAlias: { type: String, required: true },
  providerDisplayAlias: { type: String, required: true },
  onSave: { type: Function, required: true },
  onClose: { type: Function, required: true },
});

const CAPACITY_META_LOCAL = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};
const STT_TRANSPORT_META_LOCAL = {
  "gemini-live": { label: "Gemini Live (realtime " + "Web" + "Socket)" },
};
const STT_TRANSPORTS_LOCAL = Object.keys(STT_TRANSPORT_META_LOCAL);

const defaultCaps = () => Object.fromEntries(Object.keys(CAPACITY_META_LOCAL).map((key) => [key, false]));

const modelId = ref("");
const caps = ref(defaultCaps());
const capsTouched = ref({});
const thinkingFormat = ref("");
const modelType = ref("llm");
const transport = ref("");

const THINKING_FORMATS = [
  "openai",
  "claude-adaptive",
  "claude-budget",
  "gemini-budget",
  "gemini-level",
  "deepseek",
  "kimi",
  "zai",
  "qwen",
  "minimax",
  "nous",
  "hunyuan",
  "step",
  "commandcode",
];

watch(
  () => props.isOpen,
  (open) => {
    if (open) {
      modelId.value = "";
      caps.value = defaultCaps();
      capsTouched.value = {};
      thinkingFormat.value = "";
      modelType.value = "llm";
      transport.value = "";
    }
  },
);

// Hanya key yang disentuh user yang dikirim: default false = "tidak
// dideklarasikan", bukan memaksa text-only.
const capsToSend = () => {
  const out = {};
  for (const key of Object.keys(caps.value)) if (capsTouched.value[key]) out[key] = caps.value[key];
  if (thinkingFormat.value) out.thinkingFormat = thinkingFormat.value;
  return Object.keys(out).length ? out : undefined;
};
function setCap(key, value) {
  caps.value[key] = value;
  capsTouched.value[key] = true;
}

const stripAlias = (id) => {
  const prefix = `${props.providerAlias}/`;
  return id.startsWith(prefix) ? id.slice(prefix.length) : id;
};
const cleanId = computed(() => stripAlias(modelId.value.trim()));

function onModelTypeChange(event) {
  modelType.value = event.target.value;
  caps.value = defaultCaps();
  capsTouched.value = {};
  transport.value = "";
}

const testing = ref(false);
const testStatus = ref(null);
const testError = ref("");
const saving = ref(false);
async function handleTest() {
  if (!cleanId.value || testing.value) return;
  testing.value = true; testStatus.value = "testing"; testError.value = "";
  try {
    const res = await fetch("/api/models/test", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ model: `${props.providerAlias}/${cleanId.value}`, kind: modelType.value }) });
    const data = await res.json().catch(() => ({}));
    testStatus.value = data.ok ? "ok" : "error";
    testError.value = data.error || (data.ok ? "" : "Model not reachable");
  } catch (err) { testStatus.value = "error"; testError.value = err?.message || "Network error"; }
  finally { testing.value = false; }
}
async function handleSave() {
  if (!cleanId.value || saving.value) return;
  saving.value = true;
  try { await props.onSave(cleanId.value, modelType.value, modelType.value === "llm" ? capsToSend() : undefined, modelType.value === "stt" ? transport.value : null); }
  finally { saving.value = false; }
}
</script>

<template>
  <Modal :is-open="isOpen" title="Add Custom Model" @close="onClose">
    <div class="flex flex-col gap-4">
      <div class="flex flex-col gap-1.5">
        <label for="add-custom-model-type" class="text-sm font-medium text-text-main">Model type</label>
        <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
        <select
          id="add-custom-model-type"
          :value="modelType"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="onModelTypeChange"
        >
          <option value="llm">Chat / LLM</option>
          <option value="stt">Speech to text (STT)</option>
        </select>
        <p class="text-xs text-text-muted">
          {{ modelType === "llm" ? "Chat models appear in this provider's Available Models." : "Audio transcription models use /v1/audio/transcriptions." }}
        </p>
      </div>

      <div>
        <label for="add-custom-model-id" class="text-sm font-medium mb-1.5 block">Model ID</label>
        <div class="flex gap-2">
          <input
            id="add-custom-model-id"
            type="text"
            :value="modelId"
            placeholder="e.g. claude-opus-4-5"
            class="flex-1 px-3 py-2 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            @input="modelId = $event.target.value"
            @keydown.enter="handleTest"
          />
          <Button variant="secondary" icon="science" :disabled="testing || !cleanId" @click="handleTest">
            {{ testing ? "Testing..." : "Test" }}
          </Button>
        </div>
        <p v-if="testStatus === 'ok'" class="text-xs text-green-600 mt-1">Model reachable</p>
        <p v-else-if="testStatus === 'error'" class="text-xs text-red-500 mt-1 break-words">{{ testError }}</p>
        <p class="text-xs text-text-muted mt-1">
          Sent to provider as: <code class="font-mono bg-sidebar px-1 rounded">{{ cleanId || "model-id" }}</code>
        </p>
      </div>

      <div v-if="modelType === 'llm'">
        <label class="text-sm font-medium mb-1.5 block">Capabilities</label>
        <div class="flex flex-wrap gap-4">
          <Toggle
            v-for="[key, meta] in Object.entries(CAPACITY_META_LOCAL)"
            :key="key"
            :checked="!!caps[key]"
            :label="meta.label"
            :description="meta.desc"
            size="sm"
            @update:model-value="setCap(key, $event)"
            @change="setCap(key, $event)"
          />
        </div>
        <div class="flex items-center gap-2 mt-3">
          <label for="add-custom-model-thinking-format" class="text-xs text-text-muted">Thinking format</label>
          <select
            id="add-custom-model-thinking-format"
            :value="thinkingFormat"
            class="px-2.5 py-1.5 text-xs rounded-lg border border-border bg-background focus:outline-none focus:border-primary"
            @change="thinkingFormat = $event.target.value"
          >
            <option value="">Auto / provider default</option>
            <option v-for="f in THINKING_FORMATS" :key="f" :value="f">{{ f }}</option>
          </select>
        </div>
      </div>

      <div v-if="modelType === 'stt'" class="flex flex-col gap-1.5">
        <label for="add-custom-model-transport" class="text-sm font-medium text-text-main">Transport</label>
        <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
        <select
          id="add-custom-model-transport"
          :value="transport"
          class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
          @change="transport = $event.target.value"
        >
          <option value="">Provider default (REST)</option>
          <option v-for="t in STT_TRANSPORTS_LOCAL" :key="t" :value="t">{{ STT_TRANSPORT_META_LOCAL[t].label }}</option>
        </select>
        <p class="text-xs text-text-muted">Realtime transport marker for the STT dispatcher. Empty keeps the provider's REST format.</p>
      </div>

      <div class="flex gap-2 pt-1">
        <Button variant="ghost" full-width size="sm" @click="onClose">Cancel</Button>
        <Button full-width size="sm" :disabled="saving || !cleanId" @click="handleSave">
          {{ saving ? "Adding..." : "Add Model" }}
        </Button>
      </div>
    </div>
  </Modal>
</template>
