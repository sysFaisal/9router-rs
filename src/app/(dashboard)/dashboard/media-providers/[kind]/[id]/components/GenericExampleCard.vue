<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/components/GenericExampleCard.js. Run memanggil gateway nyata (path /v1/... sudah termasuk prefix, fetch tanpa tambahan /api) termasuk streaming text/event-stream dan respons binary image/ yang sudah ada; Copy menyalin teks curl lokal (kunci hanya ditampilkan ter-mask, tunnel hanya untuk cuplikan); upload gambar hanya membaca file lokal ke data URL teks; panel Response contoh tetap teks lokal dari exampleShared. Alias/model/format/koneksi tetap fallback lokal karena backend tidak punya route katalog media-providers untuk data itu. Row dari exampleShared.js dirender inline setara. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import { KIND_EXAMPLE_CONFIG } from "./exampleShared.vue";

const props = defineProps({
  providerId: { type: String, required: true },
  kind: { type: String, required: true },
});

const CLOUDFLARE_TEST_IMAGE_URL = "https://pub-1fb693cb11cc46b2b2f656f51e015a2c.r2.dev/dog.png";
const CLOUDFLARE_TEST_MASK_URL = "https://pub-1fb693cb11cc46b2b2f656f51e015a2c.r2.dev/dog-mask.png";

// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk alias, jadi konstanta ini dipertahankan.
const previewAliases = { openai: "openai", codex: "cx", xai: "xai", gemini: "gemini", huggingface: "huggingface", "cloudflare-ai": "cloudflare-ai", firecrawl: "firecrawl", exa: "exa", brave: "brave" };
// ponytail: fallback lokal untuk cuplikan curl; fetch Run selalu ke gateway /v1 same-origin.
const previewEndpoint = "http://localhost:3000";
// ponytail: tidak ada input API key di kartu ini; header Authorization hanya dikirim bila nilai ini terisi.
const previewKey = "";
// ponytail: daftar endpoint gateway dipertahankan sebagai konstanta; path sudah berprefix /v1/... dan dipakai langsung oleh fetch Run.
const previewKindEndpoints = {
  webSearch: { method: "POST", path: "/v1/search" },
  webFetch: { method: "POST", path: "/v1/web/fetch" },
  image: { method: "POST", path: "/v1/images/generations" },
  imageToText: { method: "POST", path: "/v1/images/understanding" },
  video: { method: "POST", path: "/v1/videos/generations" },
  music: { method: "POST", path: "/v1/audio/music" },
  systemone: { method: "POST", path: "/v1/systemone" },
  embedding: { method: "POST", path: "/v1/embeddings" },
  tts: { method: "POST", path: "/v1/audio/speech" },
  stt: { method: "POST", path: "/v1/audio/transcriptions" },
};
// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk model per kind.
const previewModelsByProviderKind = {
  "openai:image": [{ id: "dall-e-3", name: "DALL·E 3", params: ["n", "size", "quality", "style", "response_format"] }],
  "codex:image": [{ id: "gpt-image-1", name: "GPT Image 1", params: ["n", "size", "quality", "background", "output_format"], capabilities: ["edit"] }],
  "cloudflare-ai:image": [
    { id: "@cf/runwayml/stable-diffusion-v1-5-img2img", name: "SD 1.5 img2img", params: ["image"], capabilities: ["edit"] },
    { id: "@cf/runwayml/stable-diffusion-v1-5-inpainting", name: "SD 1.5 inpainting", params: ["image", "mask_image"], capabilities: ["edit", "mask"] },
  ],
  "huggingface:image": [{ id: "black-forest-labs/FLUX.1-dev", name: "FLUX.1 Dev", params: ["image"], capabilities: ["edit"] }],
  "xai:video": [{ id: "grok-imagine-video", name: "Grok Imagine Video", params: ["image"] }],
};
// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk format per provider.
const previewFormatsByProvider = { firecrawl: ["markdown", "text", "html"] };
// ponytail: fallback lokal untuk daftar koneksi yang bisa di-pin; backend tidak punya route katalog media-providers untuk data ini.
const previewConnectionsByProvider = {
  codex: [
    { id: "conn-codex-1", email: "work@example.com", name: "work@example.com", providerSpecificData: { chatgptPlanType: "plus" } },
    { id: "conn-codex-2", email: "personal@example.com", name: "personal@example.com", providerSpecificData: {} },
  ],
  openai: [{ id: "conn-openai-1", email: "ops@example.com", name: "Production Key", providerSpecificData: {} }],
};

function getImageEditDefaults(providerId, modelId) {
  if (providerId === "huggingface") return { image: CLOUDFLARE_TEST_IMAGE_URL };
  if (providerId !== "cloudflare-ai") return {};
  if (modelId === "@cf/runwayml/stable-diffusion-v1-5-img2img") return { image: CLOUDFLARE_TEST_IMAGE_URL };
  if (modelId === "@cf/runwayml/stable-diffusion-v1-5-inpainting")
    return { image: CLOUDFLARE_TEST_IMAGE_URL, mask_image: CLOUDFLARE_TEST_MASK_URL };
  return {};
}
function toImagePreviewSrc(value) {
  const trimmed = typeof value === "string" ? value.trim() : "";
  if (!trimmed) return "";
  if (/^(data:image\/|https?:\/\/)/i.test(trimmed)) return trimmed;
  return `data:image/png;base64,${trimmed}`;
}

const providerAlias = computed(() => previewAliases[props.providerId] || props.providerId);
const safeProviderAlias = computed(() => providerAlias.value);
const exConfig = computed(() => KIND_EXAMPLE_CONFIG[props.kind] || {});
const kindConfig = computed(() => previewKindEndpoints[props.kind] || null);
const formats = computed(() => (props.kind === "webFetch" ? previewFormatsByProvider[props.providerId] || null : null));
const hasFormats = computed(() => Array.isArray(formats.value) && formats.value.length > 0);
const extraFields = computed(() =>
  (exConfig.value.extraFields || []).map((field) =>
    field.key === "format" && hasFormats.value
      ? { ...field, options: formats.value, default: formats.value.includes(field.default) ? field.default : formats.value[0] }
      : field,
  ),
);
const kindModels = computed(() => previewModelsByProviderKind[`${props.providerId}:${props.kind}`] || []);
const KIND_NEEDS_MODEL = new Set(["image", "video", "music", "imageToText", "systemone"]);
const needsModel = computed(() => KIND_NEEDS_MODEL.has(props.kind));
const allowManualModel = computed(() => needsModel.value && kindModels.value.length === 0);

const selectedModel = ref(kindModels.value[0]?.id ?? "");
const selectedModelObj = computed(() => kindModels.value.find((m) => m.id === selectedModel.value));
const supportsEdit = computed(() => !!selectedModelObj.value?.capabilities?.includes("edit"));
const supportsMask = computed(() => !!selectedModelObj.value?.capabilities?.includes("mask"));

const input = ref(exConfig.value.defaultInput || "");
const question = ref("Does this request require urgent attention?");
const refImage = ref("");
const maskImage = ref("");
const extraValues = ref(
  extraFields.value.reduce((acc, f) => {
    acc[f.key] = f.default ?? "";
    return acc;
  }, {}),
);
const apiKey = ref(previewKey);
const useTunnel = ref(false);
const localEndpoint = ref(previewEndpoint);
const tunnelEndpoint = ref("");
const imageOutputFormat = ref("json");
const error = ref("");
const pinnedConnectionId = ref("");
const { copied: copiedCurl, copy: copyCurl } = useCopyToClipboard();

const connections = computed(() =>
  (previewConnectionsByProvider[props.providerId] || []).map((c) => {
    const plan = c.providerSpecificData?.chatgptPlanType;
    const label = c.email || c.name || c.id.slice(0, 8);
    return { ...c, label: plan ? `${label} [${plan}]` : label };
  }),
);

const endpoint = computed(() => (useTunnel.value ? tunnelEndpoint.value : localEndpoint.value));
const apiPath = computed(() => kindConfig.value?.path || "");
const modelFull = computed(() => {
  if (!needsModel.value) return safeProviderAlias.value;
  if (selectedModel.value) return `${safeProviderAlias.value}/${selectedModel.value}`;
  return allowManualModel.value ? "" : safeProviderAlias.value;
});
const imageEditDefaults = computed(() => getImageEditDefaults(props.providerId, selectedModel.value));
const effectiveRefImage = computed(() => refImage.value.trim() || imageEditDefaults.value.image || "");
const effectiveMaskImage = computed(() => maskImage.value.trim() || imageEditDefaults.value.mask_image || "");
const refImagePreviewSrc = computed(() => toImagePreviewSrc(effectiveRefImage.value));
const maskImagePreviewSrc = computed(() => toImagePreviewSrc(effectiveMaskImage.value));
const effectiveExtraValues = computed(() =>
  hasFormats.value && !formats.value.includes(extraValues.value.format)
    ? { ...extraValues.value, format: extraFields.value.find((field) => field.key === "format")?.default }
    : extraValues.value,
);
const extraBodyFromFields = computed(() =>
  Object.entries(effectiveExtraValues.value).reduce((acc, [k, v]) => {
    if (v === "" || v === null || v === undefined) return acc;
    if (typeof v === "number" && Number.isNaN(v)) return acc;
    acc[k] = v;
    return acc;
  }, {}),
);
const isFieldsShape = computed(() => selectedModelObj.value?.payloadShape === "fields");
const systemoneQuestions = computed(() => {
  if (props.kind !== "systemone") return {};
  return isFieldsShape.value
    ? {
        fields: {
          summary: {
            type: "text",
            instructions: question.value.trim() || "Extract the key request summary.",
          },
        },
      }
    : {
        questions: {
          is_urgent: {
            type: "noul",
            instructions: question.value.trim() || "Does this request require urgent attention?",
          },
        },
      };
});
const requestBody = computed(() => ({
  model: modelFull.value,
  [exConfig.value.bodyKey]: input.value,
  ...exConfig.value.extraBody,
  ...extraBodyFromFields.value,
  ...systemoneQuestions.value,
  ...(supportsEdit.value && effectiveRefImage.value ? { image: effectiveRefImage.value } : {}),
  ...(supportsMask.value && effectiveMaskImage.value ? { mask_image: effectiveMaskImage.value } : {}),
}));
const wantBinary = computed(() => props.kind === "image" && imageOutputFormat.value === "binary");
const useStreaming = computed(() => props.kind === "image" && props.providerId === "codex" && !wantBinary.value);
const apiPathWithQuery = computed(() => `${apiPath.value}${wantBinary.value ? "?response_format=binary" : ""}`);
const headersPreview = computed(
  () =>
    `-H "Content-Type: application/json" \\\n  -H "Authorization: Bearer ${apiKey.value || "YOUR_KEY"}"${pinnedConnectionId.value ? ` \\\n  -H "x-connection-id: ${pinnedConnectionId.value}"` : ""}${useStreaming.value ? ` \\\n  -H "Accept: text/event-stream"` : ""}`,
);
const curlSnippet = computed(
  () =>
    `curl -X ${kindConfig.value?.method || "POST"} ${endpoint.value}${apiPathWithQuery.value} \\\n  ${headersPreview.value} \\\n  -d '${JSON.stringify(requestBody.value)}'${wantBinary.value ? " \\\n  --output image.png" : ""}`,
);
const maskedKey = computed(() =>
  apiKey.value ? `${apiKey.value.slice(0, 8)}${"•".repeat(Math.min(20, Math.max(0, apiKey.value.length - 8)))}` : "",
);
const visibleExtraFields = computed(() =>
  extraFields.value.filter(
    (f) => kindModels.value.length === 0 || (Array.isArray(selectedModelObj.value?.params) && selectedModelObj.value.params.includes(f.key)),
  ),
);

function onExtraNumber(key, e) {
  extraValues.value[key] = e.target.value === "" ? "" : Number(e.target.value);
}
function onExtraFile(key, e) {
  const file = e.target.files?.[0];
  if (!file) return;
  const reader = new FileReader();
  reader.onload = () => {
    extraValues.value[key] = String(reader.result || "");
  };
  reader.readAsDataURL(file);
}
function hideImg(e) {
  e.currentTarget.style.display = "none";
}
function showImg(e) {
  e.currentTarget.style.display = "block";
}
const running = ref(false);
const resultText = ref("");
const binaryImageUrl = ref("");
async function handleRun() {
  if (!input.value.trim() || !modelFull.value || running.value) return;
  running.value = true; error.value = ""; resultText.value = "";
  if (binaryImageUrl.value) { try { URL.revokeObjectURL(binaryImageUrl.value); } catch {} binaryImageUrl.value = ""; }
  const start = Date.now();
  try {
    const headers = { "Content-Type": "application/json" };
    if (apiKey.value) headers["Authorization"] = `Bearer ${apiKey.value}`;
    if (pinnedConnectionId.value) headers["x-connection-id"] = pinnedConnectionId.value;
    if (useStreaming.value) headers["Accept"] = "text/event-stream";
    const body = { ...requestBody.value, model: modelFull.value };
    const res = await fetch(apiPathWithQuery.value, { method: (kindConfig.value?.method || "POST"), credentials: "same-origin", headers, body: JSON.stringify(body) });
    const latencyMs = Date.now() - start;
    if (!res.ok) { const d = await res.json().catch(() => ({})); error.value = d?.error?.message || d?.error || `HTTP ${res.status}`; return; }
    const ctype = res.headers.get("content-type") || "";
    if (ctype.startsWith("image/")) { const blob = await res.blob(); binaryImageUrl.value = URL.createObjectURL(blob); resultText.value = `⚡ ${latencyMs}ms`; return; }
    if (useStreaming.value && ctype.includes("text/event-stream") && res.body) {
      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let text = "";
      for (;;) { const { done, value } = await reader.read(); if (done) break; text += decoder.decode(value, { stream: true }); }
      resultText.value = `${text.slice(0, 4000)}\n\n⚡ ${latencyMs}ms`;
      return;
    }
    const data = await res.json().catch(() => ({}));
    resultText.value = `${JSON.stringify(data, null, 2)}\n\n⚡ ${latencyMs}ms`;
  } catch (err) { error.value = err?.message || "Network error"; }
  finally { running.value = false; }
}
</script>

<template>
  <Card v-if="kindConfig && KIND_EXAMPLE_CONFIG[kind]">
    <h2 class="text-lg font-semibold mb-4">Example</h2>
    <div class="flex flex-col gap-2.5">
      <label v-if="kindModels.length > 0" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="selectedModel"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option v-for="m in kindModels" :key="m.id" :value="m.id">{{ m.name || m.id }}</option>
          </select>
        </div>
      </label>
      <label v-else-if="allowManualModel" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="selectedModel"
            placeholder="Enter model id (provider-specific)"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
          />
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Endpoint</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
            <span class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate">{{ endpoint }}{{ apiPath }}</span>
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
          <span class="px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate block">
            <template v-if="maskedKey">{{ maskedKey }}</template>
            <span v-else class="text-text-muted italic">No key configured</span>
          </span>
        </div>
      </label>

      <label v-if="connections.length > 0" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Connection</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="pinnedConnectionId"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option value="">Auto (by priority)</option>
            <option v-for="c in connections" :key="c.id" :value="c.id">{{ c.label }}</option>
          </select>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">{{ exConfig.inputLabel }}</span>
        <div class="w-full min-w-0 flex-1">
          <div class="relative">
            <input
              v-model="input"
              :placeholder="exConfig.inputPlaceholder"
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

      <label v-if="kind === 'systemone'" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Question</span>
        <div class="w-full min-w-0 flex-1">
          <div class="relative">
            <input
              v-model="question"
              placeholder="Enter evaluation question or criteria"
              class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            />
            <button
              v-if="question"
              type="button"
              class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
              @click="question = ''"
            >
              <span class="material-symbols-outlined text-[14px]">close</span>
            </button>
          </div>
        </div>
      </label>

      <label v-if="supportsEdit" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Ref Image (URL)</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex flex-col gap-2">
            <div class="relative">
              <input
                v-model="refImage"
                :placeholder="imageEditDefaults.image || 'https://example.com/source.png'"
                class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
              />
              <button
                v-if="refImage"
                type="button"
                class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
                @click="refImage = ''"
              >
                <span class="material-symbols-outlined text-[14px]">close</span>
              </button>
            </div>
            <img
              v-if="refImagePreviewSrc"
              :src="refImagePreviewSrc"
              alt="Reference"
              class="max-h-40 rounded-lg border border-border object-contain bg-sidebar"
              loading="lazy"
              decoding="async"
              @error="hideImg"
              @load="showImg"
            />
          </div>
        </div>
      </label>

      <label v-if="supportsMask" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Mask (URL)</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex flex-col gap-2">
            <div class="relative">
              <input
                v-model="maskImage"
                :placeholder="imageEditDefaults.mask_image || 'https://example.com/mask.png'"
                class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
              />
              <button
                v-if="maskImage"
                type="button"
                class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
                @click="maskImage = ''"
              >
                <span class="material-symbols-outlined text-[14px]">close</span>
              </button>
            </div>
            <img
              v-if="maskImagePreviewSrc"
              :src="maskImagePreviewSrc"
              alt="Mask"
              class="max-h-40 rounded-lg border border-border object-contain bg-sidebar"
              loading="lazy"
              decoding="async"
              @error="hideImg"
              @load="showImg"
            />
          </div>
        </div>
      </label>

      <label
        v-for="f in visibleExtraFields"
        :key="f.key"
        class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3"
      >
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">{{ f.label }}</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-if="f.type === 'select'"
            :value="effectiveExtraValues[f.key] ?? ''"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            @change="(e) => (extraValues[f.key] = e.target.value)"
          >
            <option v-for="opt in f.options || []" :key="String(opt)" :value="opt">{{ opt === '' ? '(default)' : opt }}</option>
          </select>
          <input
            v-else-if="f.type === 'text'"
            type="text"
            :value="extraValues[f.key] ?? ''"
            :placeholder="f.placeholder"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            @input="(e) => (extraValues[f.key] = e.target.value)"
          />
          <div v-else-if="f.type === 'image'" class="flex gap-2 items-center">
            <input
              type="text"
              :value="extraValues[f.key] ?? ''"
              placeholder="https://… or click Upload"
              class="flex-1 min-w-0 px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
              @input="(e) => (extraValues[f.key] = e.target.value)"
            />
            <label class="shrink-0 inline-flex items-center gap-1 px-3 py-1.5 text-sm border border-border rounded-lg bg-background hover:bg-accent cursor-pointer transition-colors">
              <span class="material-symbols-outlined text-[16px]">upload</span>
              Upload
              <input type="file" accept="image/*" class="hidden" @change="(e) => onExtraFile(f.key, e)" />
            </label>
          </div>
          <label v-else-if="f.type === 'boolean'" class="inline-flex items-center gap-2 text-sm text-text-main">
            <input
              type="checkbox"
              :checked="extraValues[f.key] === true"
              class="size-4 accent-primary"
              @change="(e) => (extraValues[f.key] = e.target.checked)"
            />
            {{ extraValues[f.key] ? 'Enabled' : 'Disabled' }}
          </label>
          <input
            v-else
            type="number"
            :value="extraValues[f.key] ?? ''"
            :min="f.min"
            :max="f.max"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            @input="(e) => onExtraNumber(f.key, e)"
          />
        </div>
      </label>

      <label v-if="kind === 'image'" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Output Format</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="imageOutputFormat"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option value="json">JSON (Base64)</option>
            <option value="binary">Binary File</option>
          </select>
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
            <!-- ponytail: tombol Run memanggil gateway nyata (termasuk streaming/binary bila ada). -->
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
      <img v-if="binaryImageUrl" :src="binaryImageUrl" alt="result" class="max-w-full rounded-lg" />
      <pre v-if="resultText" class="text-xs font-mono bg-sidebar rounded-lg px-3 py-2.5 overflow-x-auto whitespace-pre-wrap break-all">{{ resultText }}</pre>

      <div>
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between mb-1.5">
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Response</span>
        </div>
        <pre class="bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all opacity-70">{{ exConfig.defaultResponse }}</pre>
      </div>
    </div>
  </Card>
</template>
