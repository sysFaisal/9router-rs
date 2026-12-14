<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/page.js. Static display only: provider/koneksi asal dari konstanta/API diganti preview lokal kecil bernama preview*; tombol Edit/Delete asal memanggil API -> disabled no-op; AddCustomEmbeddingModal shared belum terport Vue -> tombol Edit disabled no-op berponytail (tidak dirender sebagai blok placeholder). ProviderInfoCard/NoAuthProxyCard shared belum terport Vue -> dirender lokal setara di file ini meniru asal src/shared/components/ProviderInfoCard.js dan NoAuthProxyCard.js. -->
<script setup>
import { computed, ref } from "vue";
import { RouterLink, useRoute } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import ConnectionsCard from "../../../providers/components/ConnectionsCard.vue";
import ModelsCard from "../../../providers/components/ModelsCard.vue";
import { KIND_EXAMPLE_CONFIG } from "./components/exampleShared.vue";
import EmbeddingExampleCard from "./components/EmbeddingExampleCard.vue";
import GenericExampleCard from "./components/GenericExampleCard.vue";
import SttExampleCard from "./components/SttExampleCard.vue";
import TtsExampleCard from "./components/TtsExampleCard.vue";

// Media provider kinds — salin dari 9router src/shared/constants/providers.js MEDIA_PROVIDER_KINDS
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewKinds = [
  { id: "embedding", label: "Embedding", icon: "data_array", endpoint: { method: "POST", path: "/v1/embeddings" } },
  { id: "image", label: "Text to Image", icon: "brush", endpoint: { method: "POST", path: "/v1/images/generations" } },
  { id: "imageToText", label: "Image to Text", icon: "image_search", endpoint: { method: "POST", path: "/v1/images/understanding" } },
  { id: "tts", label: "Text To Speech", icon: "record_voice_over", endpoint: { method: "POST", path: "/v1/audio/speech" } },
  { id: "stt", label: "Speech To Text", icon: "mic", endpoint: { method: "POST", path: "/v1/audio/transcriptions" } },
  { id: "webSearch", label: "Web Search", icon: "travel_explore", endpoint: { method: "POST", path: "/v1/search" } },
  { id: "webFetch", label: "Web Fetch", icon: "language", endpoint: { method: "POST", path: "/v1/web/fetch" } },
  { id: "video", label: "Video", icon: "movie", endpoint: { method: "POST", path: "/v1/videos/generations" } },
  { id: "music", label: "Music", icon: "music_note", endpoint: { method: "POST", path: "/v1/audio/music" } },
  { id: "systemone", label: "System One", icon: "psychology", endpoint: { method: "POST", path: "/v1/systemone" }, isNew: true },
];

// Provider ringkas untuk header/preview — salin dari konstanta tetangga [kind]/page.vue (previewProviders)
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { id: "openrouter", name: "OpenRouter", color: "#F97316", textIcon: "OR", alias: "openrouter", serviceKinds: ["llm", "embedding", "tts", "imageToText", "video", "systemone"] },
  { id: "openai", name: "OpenAI", color: "#10A37F", textIcon: "OA", alias: "openai", serviceKinds: ["llm", "embedding", "tts", "stt", "image", "imageToText", "webSearch"] },
  { id: "gemini", name: "Gemini", color: "#4285F4", textIcon: "GE", alias: "gemini", serviceKinds: ["llm", "embedding", "image", "imageToText", "webSearch", "tts", "stt"] },
  { id: "voyage-ai", name: "Voyage AI", color: "#0EA5E9", textIcon: "VG", alias: "voyage", serviceKinds: ["embedding"] },
  { id: "together", name: "Together AI", color: "#0F6FFF", textIcon: "TG", alias: "together", serviceKinds: ["llm", "embedding"] },
  { id: "mistral", name: "Mistral", color: "#FF7000", textIcon: "MI", alias: "mistral", serviceKinds: ["llm", "imageToText", "embedding"] },
  { id: "codex", name: "OpenAI Codex", color: "#3B82F6", textIcon: "CO", alias: "cx", serviceKinds: ["llm", "image", "stt"], kindNotice: { image: "Image generation requires a Plus/Pro ChatGPT plan." },
    notice: { text: "This service shares your existing connections.", apiKeyUrl: "https://platform.openai.com/api-keys" } },
  { id: "black-forest-labs", name: "Black Forest Labs", color: "#111827", textIcon: "BF", alias: "black-forest-labs", serviceKinds: ["image"] },
  { id: "edge-tts", name: "Edge TTS", color: "#0078D4", textIcon: "ET", alias: "edge-tts", noAuth: true, serviceKinds: ["tts"] },
  { id: "elevenlabs", name: "ElevenLabs", color: "#6C47FF", textIcon: "EL", alias: "el", serviceKinds: ["tts", "stt"] },
  { id: "deepgram", name: "Deepgram", color: "#13EF93", textIcon: "DG", alias: "deepgram", serviceKinds: ["stt"] },
  { id: "groq", name: "Groq", color: "#F55036", textIcon: "GQ", alias: "groq", serviceKinds: ["llm", "imageToText", "stt"] },
  { id: "anthropic", name: "Anthropic", color: "#D97757", textIcon: "AN", alias: "anthropic", serviceKinds: ["llm", "imageToText"] },
  { id: "xai", name: "xAI (Grok)", color: "#1DA1F2", textIcon: "XA", alias: "xai", serviceKinds: ["llm", "imageToText", "webSearch", "image", "video", "stt", "tts"] },
  { id: "vertex", name: "Vertex AI", color: "#4285F4", textIcon: "VX", alias: "vertex", serviceKinds: ["llm", "imageToText", "video"] },
  { id: "ollama-local", name: "Ollama Local", color: "#ffffffff", textIcon: "OL", alias: "ollama-local", serviceKinds: ["llm", "systemone", "tts", "embedding"] },
  { id: "opencode", name: "OpenCode Free", color: "#E87040", textIcon: "OC", alias: "opencode", noAuth: true, serviceKinds: ["llm", "systemone"] },
  { id: "google-tts", name: "Google TTS", color: "#4285F4", textIcon: "GT", alias: "google-tts", noAuth: true, serviceKinds: ["tts"] },
  { id: "exa", name: "Exa", color: "#2563EB", textIcon: "EX", alias: "exa", serviceKinds: ["webSearch"] },
  { id: "firecrawl", name: "Firecrawl", color: "#F59E0B", textIcon: "FC", alias: "firecrawl", serviceKinds: ["webFetch"], fetchConfig: { formats: ["markdown", "text", "html"], maxCharacters: 100000 } },
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewOauthProviderIds = ["codex", "gemini"];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewWebLoginProviderIds = ["chatgpt-web", "gemini-web", "grok-web", "muse-web", "deepseek-web", "uc-web"];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCustomNode = { id: "custom-embedding-voyage", name: "Custom Embedding", prefix: "voyage", color: "#6366F1", textIcon: "CE" };
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProxyPools = [
  { id: "pool-1", name: "Default Pool" },
  { id: "pool-2", name: "EU Pool" },
];
// ponytail: SEARCH_VIA_CHAT_CONFIG asal dari providers searchViaChat — diringkas untuk ProviderInfoCard lokal.
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewSearchViaChatConfig = { mode: "chat-completions", defaultModel: "claude-3-opus", pricingUrl: "https://anthropic.com", freeTier: "available" };

const FIELD_SCHEMA = {
  mode: { label: "Mode", format: (v) => v },
  defaultModel: { label: "Model", format: (v) => v, mono: true },
  baseUrl: { label: "Endpoint", format: (v) => v, isLink: true, mono: true },
  costPerQuery: { label: "Cost / call", format: (v) => (v === 0 ? "Free" : `$${Number(v).toFixed(4)}`) },
  pricingUrl: { label: "Pricing", format: () => "View pricing", isLink: true },
  freeTier: { label: "Free tier", format: (v) => v },
  freeMonthlyQuota: { label: "Free quota", format: (v) => (v === 0 ? "—" : v >= 999999 ? "Unlimited" : `${Number(v).toLocaleString()} / mo`) },
  searchTypes: { label: "Types", format: (v) => v.join(", ") },
  formats: { label: "Formats", format: (v) => v.join(", ") },
  maxMaxResults: { label: "Max results", format: (v) => v },
  maxCharacters: { label: "Max chars", format: (v) => Number(v).toLocaleString() },
};
const NONE_PROXY_POOL_VALUE = "__none__";
const STRATEGIES = [
  { value: "none", label: "None (single pool)" },
  { value: "round-robin", label: "Round-robin" },
  { value: "random", label: "Random" },
];

const route = useRoute();
// ponytail: routing dinamis kind/id dibaca dari route params Vue (pola halaman tetangga [kind]/page.vue useRoute); penyederhanaan preview: provider tak dikenal -> fallback provider pertama yang cocok dengan kind bila ada, bukan notFound asal.
const routeKind = computed(() => String(route.params.kind || ""));
const routeId = computed(() => String(route.params.id || ""));
const kindConfig = computed(() => previewKinds.find((k) => k.id === routeKind.value) || previewKinds[0]);
const isCustom = computed(() => routeId.value.startsWith("custom-embedding-") && routeKind.value === "embedding");

const builtInProvider = computed(() => previewProviders.find((p) => p.id === routeId.value) || null);
const provider = computed(() => {
  if (isCustom.value) return previewCustomNode;
  if (builtInProvider.value) return builtInProvider.value;
  return previewProviders.find((p) => (p.serviceKinds || []).includes(routeKind.value)) || previewProviders[0];
});
const kinds = computed(() => (isCustom.value ? ["embedding"] : provider.value.serviceKinds ?? ["llm"]));
const loginProviderId = computed(() =>
  !isCustom.value && previewWebLoginProviderIds.includes(routeId.value) ? routeId.value : null,
);
const kindNoticeText = computed(() => (!isCustom.value ? provider.value.kindNotice?.[routeKind.value] : undefined));
const providerNoticeText = computed(() =>
  !isCustom.value && provider.value.notice?.text && !provider.value.deprecated ? provider.value.notice.text : undefined,
);
const providerInfoConfig = computed(() => {
  const p = provider.value;
  const kind = routeKind.value;
  if (kind === "webFetch") return p.fetchConfig;
  if (kind === "tts") return p.ttsConfig;
  if (kind === "stt") return p.sttConfig;
  if (kind === "embedding") return p.embeddingConfig;
  if (kind === "systemone") return p.systemoneConfig;
  return p.searchConfig || (p.searchViaChat ? { mode: "chat-completions", defaultModel: p.searchViaChat?.defaultModel, pricingUrl: p.searchViaChat?.pricingUrl, freeTier: p.searchViaChat?.freeTier } : previewSearchViaChatConfig);
});
// ponytail: kondisi asal menampilkan ProviderInfoCard hanya bila ada config; static preview menampilkan kartu untuk semua provider non-custom memakai previewSearchViaChatConfig sebagai fallback config.
const showProviderInfo = computed(() => !isCustom.value);
const providerInfoRows = computed(() => {
  const cfg = providerInfoConfig.value || {};
  return Object.entries(FIELD_SCHEMA)
    .filter(([key]) => cfg[key] !== undefined && cfg[key] !== null && cfg[key] !== "")
    .map(([key, schema]) => ({ key, label: schema.label, value: schema.format(cfg[key]), isLink: schema.isLink, mono: schema.mono, raw: cfg[key] }));
});
const signupUrl = computed(() => provider.value.notice?.apiKeyUrl || provider.value.website);

// NoAuthProxyCard lokal — asal menyimpan via API settings; static preview -> hanya state lokal.
const proxyPoolId = ref(NONE_PROXY_POOL_VALUE);
const rotateStrategy = ref("none");
const canRotate = computed(() => previewProxyPools.length >= 2);
const isRotation = computed(() => rotateStrategy.value !== "none");
const proxyPoolOptions = computed(() => [
  { value: NONE_PROXY_POOL_VALUE, label: "None (direct)" },
  ...previewProxyPools.map((pool) => ({ value: pool.id, label: pool.name })),
]);

// ponytail: Edit/Delete tombol header asal membuka AddCustomEmbeddingModal / memanggil API delete -> disabled no-op pada static preview.
function noopAction() {}
</script>

<template>
  <div class="flex flex-col gap-8">
    <div>
      <RouterLink
        :to="`/dashboard/media-providers/${routeKind}`"
        class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4"
      >
        <span class="material-symbols-outlined text-lg">arrow_back</span>
        {{ kindConfig.label }}
      </RouterLink>

      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:gap-4">
        <div class="size-12 rounded-lg flex items-center justify-center shrink-0" :style="{ backgroundColor: `${provider.color}15` }">
          <ProviderIcon
            :src="`/providers/${provider.id}.png`"
            :alt="provider.name"
            :size="48"
            class="object-contain rounded-lg max-w-[48px] max-h-[48px]"
            :fallback-text="provider.textIcon || provider.id.slice(0, 2).toUpperCase()"
            :fallback-color="provider.color"
          />
        </div>
        <div class="flex-1">
          <div class="flex flex-wrap items-center gap-2 sm:gap-3">
            <h1 class="text-3xl font-semibold tracking-tight">{{ provider.name }}</h1>
            <a
              v-if="!isCustom && provider.notice?.apiKeyUrl"
              :href="provider.notice.apiKeyUrl"
              target="_blank"
              rel="noopener noreferrer"
              class="text-xs text-primary hover:underline inline-flex items-center gap-1"
            >
              <span class="material-symbols-outlined text-sm">open_in_new</span>
              Get API Key
            </a>
          </div>
          <div class="flex items-center gap-1.5 mt-1 flex-wrap">
            <Badge v-if="isCustom" variant="default" size="sm">Custom · {{ previewCustomNode.prefix }}</Badge>
            <Badge v-for="k in kinds" :key="k" :variant="k === routeKind ? 'primary' : 'default'" size="sm">{{ k.toUpperCase() }}</Badge>
          </div>
        </div>
        <div v-if="isCustom" class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
          <!-- ponytail: tombol Edit asal membuka AddCustomEmbeddingModal (shared belum terport Vue) -> disabled no-op pada static preview. -->
          <Button size="sm" variant="secondary" icon="edit" disabled @click="noopAction">Edit</Button>
          <!-- ponytail: tombol Delete asal memanggil API provider-nodes -> disabled no-op pada static preview. -->
          <Button size="sm" variant="secondary" icon="delete" disabled @click="noopAction">Delete</Button>
        </div>
      </div>
    </div>

    <div
      v-if="kindNoticeText"
      class="flex items-start gap-3 px-4 py-3 rounded-lg bg-amber-500/10 border border-amber-500/30 text-amber-600 dark:text-amber-400"
    >
      <span class="material-symbols-outlined text-[20px] mt-0.5">warning</span>
      <p class="text-sm">{{ kindNoticeText }}</p>
    </div>

    <div
      v-if="providerNoticeText"
      class="flex flex-col gap-2 rounded-lg border border-blue-500/30 bg-blue-500/10 px-3 py-2 sm:flex-row sm:items-center"
    >
      <span class="material-symbols-outlined text-[16px] text-blue-500 shrink-0">info</span>
      <p class="min-w-0 flex-1 text-xs leading-relaxed text-blue-600 dark:text-blue-400">{{ providerNoticeText }}</p>
      <a
        v-if="provider.notice?.apiKeyUrl"
        :href="provider.notice.apiKeyUrl"
        target="_blank"
        rel="noopener noreferrer"
        class="inline-flex justify-center rounded bg-blue-600 px-2 py-1 text-xs font-medium text-white transition-colors hover:bg-blue-700 sm:py-0.5"
      >
        Get API Key →
      </a>
    </div>

    <!-- ponytail: NoAuthProxyCard shared belum terport Vue — dirender lokal setara di file ini; simpan asal via API settings -> hanya state lokal pada static preview. -->
    <Card v-if="!isCustom && provider.noAuth">
      <div class="flex items-center gap-3 mb-4">
        <div class="inline-flex items-center justify-center w-10 h-10 rounded-full bg-green-500/10 text-green-500">
          <span class="material-symbols-outlined text-[20px]">lock_open</span>
        </div>
        <div class="flex-1">
          <p class="text-sm font-medium">No authentication required</p>
          <p class="text-xs text-text-muted">This provider is ready to use. Optionally route requests through a proxy pool to bypass IP-based limits.</p>
        </div>
      </div>
      <label class="flex min-w-0 flex-col gap-1.5">
        <span class="text-sm font-medium text-text-main">Proxy Pool</span>
        <select
          v-model="proxyPoolId"
          :disabled="isRotation"
          class="py-2 px-3 text-sm text-text-main bg-white dark:bg-white/5 border border-black/10 dark:border-white/10 rounded-md focus:ring-1 focus:ring-primary/30 focus:border-primary/50 focus:outline-none transition-all disabled:opacity-50"
        >
          <option v-for="opt in proxyPoolOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
        </select>
        <span v-if="isRotation" class="text-xs text-text-muted">Pool selector is ignored when rotation is active — all active pools are used.</span>
      </label>
      <div class="flex flex-col gap-2 mt-4">
        <label class="text-sm font-medium text-text-main">Rotation Strategy</label>
        <select
          v-model="rotateStrategy"
          class="py-2 px-3 text-sm text-text-main bg-white dark:bg-white/5 border border-black/10 dark:border-white/10 rounded-md focus:ring-1 focus:ring-primary/30 focus:border-primary/50 focus:outline-none transition-all disabled:opacity-50"
        >
          <option v-for="s in STRATEGIES" :key="s.value" :value="s.value" :disabled="s.value !== 'none' && !canRotate">{{ s.label }}</option>
        </select>
        <p class="text-xs text-text-muted">
          <template v-if="!canRotate">Need at least 2 active proxy pools for rotation.</template>
          <template v-else-if="isRotation && rotateStrategy === 'round-robin'">Rotating through all {{ previewProxyPools.length }} active pools in order. State is in-memory (resets on restart).</template>
          <template v-else-if="isRotation">Picking a random pool from {{ previewProxyPools.length }} active pools each request.</template>
          <template v-else>Uses the selected pool above. Set to Round-robin or Random to rotate across all active pools.</template>
        </p>
      </div>
    </Card>
    <Card v-else-if="routeKind === 'stt' && previewOauthProviderIds.includes(routeId)">
      <p class="text-sm text-text-muted mb-3">This service shares your existing OAuth connections.</p>
      <RouterLink :to="`/dashboard/providers/${routeId}`" class="text-primary hover:underline">Manage OAuth connections →</RouterLink>
    </Card>
    <ConnectionsCard v-else :provider-id="routeId" :is-oauth="false" :login-provider-id="loginProviderId" />

    <ModelsCard
      v-if="routeKind !== 'tts' && routeKind !== 'webSearch' && routeKind !== 'webFetch'"
      :provider-id="routeId"
      :kind-filter="routeKind"
      :provider-alias-override="isCustom ? previewCustomNode.prefix : undefined"
    />

    <!-- ponytail: ProviderInfoCard shared belum terport Vue — dirender lokal setara di file ini meniru asal src/shared/components/ProviderInfoCard.js. -->
    <Card v-if="showProviderInfo">
      <div class="flex items-center justify-between mb-3">
        <h2 class="text-lg font-semibold">{{ kindConfig.label }} Config</h2>
        <a
          v-if="signupUrl"
          :href="signupUrl"
          target="_blank"
          rel="noopener noreferrer"
          class="text-xs text-primary hover:underline inline-flex items-center gap-1"
        >
          <span class="material-symbols-outlined text-sm">open_in_new</span>
          Get API Key
        </a>
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-x-6 gap-y-2">
        <div v-for="r in providerInfoRows" :key="r.key" class="flex items-center gap-3 min-w-0">
          <span class="text-xs text-text-muted w-28 shrink-0">{{ r.label }}</span>
          <a
            v-if="r.isLink"
            :href="r.raw"
            target="_blank"
            rel="noopener noreferrer"
            :class="r.mono ? 'text-sm text-primary hover:underline truncate font-mono' : 'text-sm text-primary hover:underline truncate'"
            >{{ r.value }}</a
          >
          <span v-else :class="r.mono ? 'text-sm text-text-main truncate font-mono' : 'text-sm text-text-main truncate'">{{ r.value }}</span>
        </div>
        <div v-if="providerNoticeText" class="flex items-start gap-3 min-w-0 sm:col-span-2">
          <span class="text-xs text-text-muted w-28 shrink-0 mt-0.5">Notice</span>
          <span class="text-sm text-text-main leading-relaxed">{{ providerNoticeText }}</span>
        </div>
      </div>
    </Card>

    <EmbeddingExampleCard v-if="routeKind === 'embedding'" :provider-id="routeId" :custom-alias="isCustom ? previewCustomNode.prefix : undefined" />
    <TtsExampleCard v-if="routeKind === 'tts'" :provider-id="routeId" />
    <SttExampleCard v-if="routeKind === 'stt' && !isCustom" :provider-id="routeId" />
    <GenericExampleCard v-if="!isCustom && KIND_EXAMPLE_CONFIG[routeKind]" :provider-id="routeId" :kind="routeKind" />
  </div>
</template>
