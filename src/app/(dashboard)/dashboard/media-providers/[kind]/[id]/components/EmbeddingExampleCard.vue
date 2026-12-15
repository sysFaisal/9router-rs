<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/components/EmbeddingExampleCard.js. Run memanggil gateway nyata POST /v1/embeddings (tanpa prefix /api) dengan header Authorization dari input API key bila diisi; Copy menyalin teks curl lokal (endpoint/tunnel hanya untuk cuplikan); daftar alias/model dan panel Response contoh tetap data katalog backend nyata. -->
<script setup>
import { computed, ref, onMounted } from "vue";
import Card from "@/shared/components/Card.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const props = defineProps({
  providerId: { type: String, required: true },
  customAlias: { type: String, default: undefined },
});

// ponytail: alias dari GET /api/providers/catalog (field alias backend);
// daftar model per-kind dari GET /v1/models (model dengan prefix alias).
// Katalog backend bisa tidak membawa model media per-kind -> daftar kosong jujur.
const catalogAliasById = ref({});
const catalogModelsByAlias = ref({});
const aliasLoadError = ref("");
async function loadMediaCatalog() {
  try {
    const [catRes, v1Res] = await Promise.all([
      fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" }),
      fetch("/v1/models", { credentials: "same-origin" }),
    ]);
    const catData = await catRes.json().catch(() => null);
    if (!catRes.ok) throw new Error(catData?.error ? String(catData.error) : `HTTP ${catRes.status}`);
    if (!catData || !Array.isArray(catData.providers)) throw new Error("Invalid provider catalog response");
    const byId = {};
    for (const pr of catData.providers) {
      if (pr && String(pr.id || "").trim()) byId[String(pr.id)] = String(pr.alias || pr.id);
    }
    catalogAliasById.value = byId;
    const v1Data = await v1Res.json().catch(() => null);
    const items = v1Res.ok && v1Data ? (Array.isArray(v1Data) ? v1Data : Array.isArray(v1Data.data) ? v1Data.data : []) : [];
    const byAlias = {};
    for (const item of items) {
      const id = typeof item?.id === "string" ? item.id : "";
      if (!id || !id.includes("/")) continue;
      const alias = id.slice(0, id.indexOf("/"));
      const mid = id.slice(id.indexOf("/") + 1);
      (byAlias[alias] ||= []).push({ id: mid, name: mid });
    }
    catalogModelsByAlias.value = byAlias;
  } catch (e) {
    catalogAliasById.value = {};
    catalogModelsByAlias.value = {};
    aliasLoadError.value = e?.message || "Failed to load provider catalog";
  }
}
onMounted(loadMediaCatalog);


const INPUT_TYPE_VALUES = ["query", "passage"];
const DEFAULT_INPUT_TYPE = "query";
const DEFAULT_RESPONSE_EXAMPLE = `{
  "object": "list",
  "data": [{
    "object": "embedding",
    "index": 0,
    "embedding": [0.002301, -0.019212, 0.004815, -0.031249, ...]
  }],
  "model": "...",
  "usage": { "prompt_tokens": 9, "total_tokens": 9 }
}`;

const isCustom = computed(() => typeof props.providerId === "string" && props.providerId.startsWith("custom-embedding-"));
const providerAlias = computed(() =>
  isCustom.value ? props.customAlias || props.providerId : catalogAliasById.value[props.providerId] || props.providerId,
);
const embeddingModels = computed(() => (isCustom.value ? [] : catalogModelsByAlias.value[providerAlias.value] || []));
const selectedModel = ref(embeddingModels.value[0]?.id ?? "");
const selectedModelObj = computed(() => embeddingModels.value.find((m) => m.id === selectedModel.value));
const allowedParams = computed(() => (Array.isArray(selectedModelObj.value?.params) ? selectedModelObj.value.params : []));
const input = ref("The quick brown fox jumps over the lazy dog");
const dimensions = ref("");
const inputType = ref(DEFAULT_INPUT_TYPE);
const apiKey = ref("");
const useTunnel = ref(false);
const localEndpoint = ref(typeof window !== "undefined" ? window.location.origin : "");
const tunnelEndpoint = ref("");
const error = ref("");
const { copied: copiedCurl, copy: copyCurl } = useCopyToClipboard();

const endpoint = computed(() => (useTunnel.value ? tunnelEndpoint.value : localEndpoint.value));
const modelFull = computed(() => (selectedModel.value ? `${providerAlias.value}/${selectedModel.value}` : ""));
const buildBody = computed(() => {
  const body = { model: modelFull.value, input: input.value.trim() };
  const dim = Number(dimensions.value);
  if (dimensions.value && Number.isFinite(dim) && dim > 0) body.dimensions = dim;
  if (allowedParams.value.includes("input_type")) body.input_type = inputType.value;
  return body;
});
const curlSnippet = computed(
  () =>
    `curl -X POST ${endpoint.value}/v1/embeddings \\\n  -H "Content-Type: application/json" \\\n  -H "Authorization: Bearer ${apiKey.value || "YOUR_KEY"}" \\\n  -d '${JSON.stringify(buildBody.value)}'`,
);

function onEndpointInput(e) {
  if (useTunnel.value) tunnelEndpoint.value = e.target.value;
  else localEndpoint.value = e.target.value;
}
const running = ref(false);
const resultText = ref("");
async function handleRun() {
  if (!input.value.trim() || !modelFull.value || running.value) return;
  running.value = true; error.value = ""; resultText.value = "";
  const start = Date.now();
  try {
    const headers = { "Content-Type": "application/json" };
    if (apiKey.value) headers["Authorization"] = `Bearer ${apiKey.value}`;
    const res = await fetch("/v1/embeddings", { method: "POST", credentials: "same-origin", headers, body: JSON.stringify(buildBody.value) });
    const latencyMs = Date.now() - start;
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { error.value = data?.error?.message || data?.error || `HTTP ${res.status}`; return; }
    const clone = JSON.parse(JSON.stringify(data));
    (clone.data || []).forEach((item) => { if (Array.isArray(item.embedding) && item.embedding.length > 4) item.embedding = [...item.embedding.slice(0, 4).map((v) => Number.parseFloat(Number(v).toFixed(6))), `... (${item.embedding.length} dims)`]; });
    resultText.value = `${JSON.stringify(clone, null, 2)}\n\n⚡ ${latencyMs}ms`;
  } catch (err) { error.value = err?.message || "Network error"; }
  finally { running.value = false; }
}
</script>

<template>
  <div>
  <p v-if="aliasLoadError" role="alert" class="text-xs text-red-500 mb-3">{{ aliasLoadError }}</p>
  <Card>
    <h2 class="text-lg font-semibold mb-4">Example</h2>
    <div class="flex flex-col gap-2.5">
      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-if="isCustom"
            v-model="selectedModel"
            placeholder="e.g. voyage-3, embed-english-v3.0, text-embedding-3-small"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
          />
          <select
            v-else
            v-model="selectedModel"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option v-for="m in embeddingModels" :key="m.id" :value="m.id">{{ m.name || m.id }}</option>
          </select>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Endpoint</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
            <input
              :value="endpoint"
              placeholder="http://localhost:3000"
              class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
              @input="onEndpointInput"
            />
            <button
              v-if="tunnelEndpoint"
              type="button"
              :title="useTunnel ? 'Using tunnel' : 'Using local'"
              :class="useTunnel ? 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-brand-500/40 bg-brand-500/10 text-primary' : 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-border text-text-muted hover:text-primary'"
              @click="useTunnel = !useTunnel"
            >
              <span class="material-symbols-outlined text-[14px]">wifi_tethering</span>
              Tunnel
            </button>
          </div>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">API Key</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="apiKey"
            type="password"
            placeholder="sk-..."
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
          />
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Input</span>
        <div class="w-full min-w-0 flex-1">
          <div class="relative">
            <input
              v-model="input"
              class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            />
            <button
              v-if="input"
              type="button"
              class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
              @click="input = ''"
            >
              <span class="material-symbols-outlined text-[14px]">close</span>
            </button>
          </div>
        </div>
      </label>

      <label
        v-if="allowedParams.includes('input_type')"
        class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3"
      >
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Input Type</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="inputType"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option v-for="v in INPUT_TYPE_VALUES" :key="v" :value="v">{{ v }}</option>
          </select>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Dimensions</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="dimensions"
            type="number"
            min="1"
            placeholder="optional, e.g. 512, 1024 (leave empty for default)"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          />
        </div>
      </label>

      <div class="mt-1">
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between mb-1.5">
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Request</span>
          <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
            <button
              type="button"
              class="inline-flex items-center gap-1 text-xs text-text-muted hover:text-primary transition-colors"
              @click="copyCurl('curl', curlSnippet)"
            >
              <span class="material-symbols-outlined text-[14px]">{{ copiedCurl === 'curl' ? 'check' : 'content_copy' }}</span>
              {{ copiedCurl === 'curl' ? 'Copied' : 'Copy' }}
            </button>
            <!-- ponytail: tombol Run memanggil gateway nyata POST /v1/embeddings. -->
            <button
              type="button"
              :disabled="running"
              class="flex w-full sm:w-auto items-center justify-center gap-1.5 px-3 py-1 rounded-lg bg-[#e56a4a] text-white text-xs font-medium hover:bg-[#c24a2f] transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
              @click="handleRun"
            >
              <span class="material-symbols-outlined text-[14px]">play_arrow</span>
              Run
            </button>
          </div>
        </div>
        <pre class="bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all">{{ curlSnippet }}</pre>
      </div>

      <p v-if="error" class="text-xs text-red-500 break-words">{{ error }}</p>
      <pre v-if="resultText" class="text-xs font-mono bg-sidebar rounded-lg px-3 py-2.5 overflow-x-auto whitespace-pre-wrap break-all">{{ resultText }}</pre>

      <div>
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between mb-1.5">
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Response</span>
        </div>
        <pre class="bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all opacity-70">{{ DEFAULT_RESPONSE_EXAMPLE }}</pre>
      </div>
    </div>
  </Card>
  </div>
</template>
