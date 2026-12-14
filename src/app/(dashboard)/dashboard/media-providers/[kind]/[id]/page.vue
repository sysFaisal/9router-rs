<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/page.js. Katalog provider tetap konstanta lokal (backend tidak punya route katalog media-providers selain voices); Connections transport kini dari GET /api/connections nyata dengan fallback konstanta lokal (ConnectionsCard shared di folder providers milik worker lain masih preview lokal, jadi daftar koneksi nyata dirender lokal di sini mengikuti Leptos); opsi proxy pool dari GET /api/proxy-pools; tombol Delete custom node kini DELETE /api/provider-nodes/{id} nyata lalu navigasi kembali ke kind; tombol API lain tetap disabled/no-op mengikuti Leptos. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { RouterLink, useRoute } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import NoAuthProxyCard from "@/shared/components/NoAuthProxyCard.vue";
import ProviderInfoCard from "@/shared/components/ProviderInfoCard.vue";
import AddCustomEmbeddingModal from "@/shared/components/AddCustomEmbeddingModal.vue";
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

const NONE_PROXY_POOL_VALUE = "__none__";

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

// NoAuthProxyCard shared dipakai langsung (di bawah). ponytail: Leptos referensi juga hanya state lokal proxyPoolId/rotateStrategy di halaman ini (penyimpanan proxy ada di halaman proxy-pools); opsi pool kini dari GET /api/proxy-pools nyata, fallback previewProxyPools.
const showEditCustomEmbedding = ref(false);
const proxyPoolId = ref(NONE_PROXY_POOL_VALUE);
const rotateStrategy = ref("none");
const proxyPools = ref(previewProxyPools);
const detailConnections = ref(null);
const deleteBusy = ref(false);
const deleteError = ref("");
const router = useRouter();

function isNonEmptyValue(v) {
  if (v === null || v === undefined) return false;
  if (typeof v === "string") return v.trim() !== "";
  if (typeof v === "boolean") return v;
  if (Array.isArray(v)) return v.length > 0;
  if (typeof v === "object") return Object.keys(v).length > 0;
  return true;
}

async function loadProxyPools() {
  try {
    const res = await fetch("/api/proxy-pools", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (Array.isArray(data?.proxyPools)) {
      proxyPools.value = data.proxyPools
        .filter((p) => p && typeof p.id === "string" && p.id.trim())
        .map((p) => ({ id: p.id, name: typeof p.name === "string" ? p.name : p.id }));
    }
  } catch { /* ponytail: fallback preview */ }
}

async function loadDetailConnections() {
  try {
    const res = await fetch("/api/connections", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!Array.isArray(data)) return;
    const pid = String(route.params.id || "");
    const mapped = [];
    for (const v of data) {
      const provider = typeof v?.provider === "string" ? v.provider.trim() : "";
      const id = typeof v?.id === "string" ? v.id.trim() : "";
      if (provider !== pid || !id) continue;
      const ts = typeof v.testStatus === "string" ? v.testStatus.toLowerCase() : "";
      const status = isNonEmptyValue(v.lastError) || isNonEmptyValue(v.errorCode) || ts === "error" || ts === "expired" || ts === "unavailable" ? "error" : "active";
      mapped.push({ id, status, isActive: v.isActive !== false });
    }
    detailConnections.value = mapped;
  } catch { /* ponytail: fallback teks statis */ }
}
onMounted(() => { loadProxyPools(); loadDetailConnections(); });

// ponytail: Delete custom node kini nyata (Leptos masih disabled di slice statis).
async function handleDeleteCustom() {
  if (deleteBusy.value) return;
  deleteBusy.value = true;
  deleteError.value = "";
  try {
    const res = await fetch(`/api/provider-nodes/${encodeURIComponent(String(route.params.id || ""))}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) {
      const body = await res.json().catch(() => null);
      deleteError.value = typeof body?.error === "string" && body.error.trim() ? body.error : "Permintaan gagal. Silakan coba lagi.";
      return;
    }
    router.push(`/dashboard/media-providers/${routeKind.value}`);
  } catch {
    deleteError.value = "Tidak dapat terhubung ke server.";
  } finally {
    deleteBusy.value = false;
  }
}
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
          <Button size="sm" variant="secondary" icon="edit" @click="showEditCustomEmbedding = true">Edit</Button>
          <Button size="sm" variant="secondary" icon="delete" :disabled="deleteBusy" @click="handleDeleteCustom">Delete</Button>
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

    <p v-if="deleteError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ deleteError }}</p>

    <NoAuthProxyCard v-if="!isCustom && provider.noAuth" :provider-id="routeId" :proxy-pools="proxyPools" :proxy-pool-id="proxyPoolId" :rotate-strategy="rotateStrategy" @update:proxy-pool-id="(v) => (proxyPoolId = v)" @update:rotate-strategy="(v) => (rotateStrategy = v)" />
    <Card v-else-if="routeKind === 'stt' && previewOauthProviderIds.includes(routeId)">
      <p class="text-sm text-text-muted mb-3">This service shares your existing OAuth connections.</p>
      <RouterLink :to="`/dashboard/providers/${routeId}`" class="text-primary hover:underline">Manage OAuth connections →</RouterLink>
    </Card>
    <!-- ponytail: ConnectionsCard shared (folder providers, milik worker lain) masih preview lokal; daftar koneksi nyata dari GET /api/connections dirender lokal mengikuti Leptos. -->
    <Card v-else-if="detailConnections && detailConnections.length > 0">
      <h2 class="text-lg font-semibold mb-3">Connections</h2>
      <div class="flex flex-col gap-2 text-sm">
        <div v-for="conn in detailConnections" :key="conn.id" class="flex items-center justify-between gap-3">
          <span class="min-w-0 truncate">{{ conn.id }}</span>
          <span class="shrink-0 text-xs text-text-muted">{{ conn.status }} · {{ conn.isActive ? "active" : "inactive" }}</span>
        </div>
      </div>
      <div class="mt-3">
        <RouterLink to="/dashboard/providers" class="text-primary hover:underline text-sm">Open Providers →</RouterLink>
      </div>
    </Card>
    <ConnectionsCard v-else :provider-id="routeId" :is-oauth="false" :login-provider-id="loginProviderId" />

    <ModelsCard
      v-if="routeKind !== 'tts' && routeKind !== 'webSearch' && routeKind !== 'webFetch'"
      :provider-id="routeId"
      :kind-filter="routeKind"
      :provider-alias-override="isCustom ? previewCustomNode.prefix : undefined"
    />

    <ProviderInfoCard v-if="showProviderInfo && providerInfoConfig" :config="providerInfoConfig" :provider="provider" :title="`${kindConfig.label} Config`" />
    <AddCustomEmbeddingModal :is-open="showEditCustomEmbedding" :node="{ name: previewCustomNode.name, prefix: previewCustomNode.prefix, baseUrl: previewCustomNode.baseUrl || '' }" @close="showEditCustomEmbedding = false" @update:is-open="(v) => (showEditCustomEmbedding = v)" />

    <EmbeddingExampleCard v-if="routeKind === 'embedding'" :provider-id="routeId" :custom-alias="isCustom ? previewCustomNode.prefix : undefined" />
    <TtsExampleCard v-if="routeKind === 'tts'" :provider-id="routeId" />
    <SttExampleCard v-if="routeKind === 'stt' && !isCustom" :provider-id="routeId" />
    <GenericExampleCard v-if="!isCustom && KIND_EXAMPLE_CONFIG[routeKind]" :provider-id="routeId" :kind="routeKind" />
  </div>
</template>
