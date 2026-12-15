<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/page.js. Provider dari GET /api/providers/catalog + GET /api/provider-nodes (id tak dikenal -> Provider not found); koneksi dari GET /api/connections; proxy pools dari GET /api/proxy-pools. -->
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
// ponytail: MEDIA kinds endpoint paths are the public gateway contract
// (/v1/*), not provider data — kept as constants. Provider data itself comes
// from GET /api/providers/catalog + GET /api/provider-nodes + GET
// /api/connections below; unknown ids show Provider not found (no fallback).
const KIND_CONFIGS = [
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
const catalogProviders = ref([]);
const catalogLoading = ref(true);
const catalogError = ref("");
const customNodes = ref([]);
const OAUTH_PROVIDER_IDS = new Set(["codex", "gemini"]);
const WEB_LOGIN_PROVIDER_IDS = new Set(["chatgpt-web", "gemini-web", "grok-web", "muse-web", "deepseek-web", "uc-web"]);
async function loadCatalogAndNodes() {
  catalogLoading.value = true;
  catalogError.value = "";
  try {
    const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
    catalogProviders.value = data.providers.filter((r) => r && String(r.id || "").trim());
  } catch (e) {
    catalogProviders.value = [];
    catalogError.value = e?.message || "Failed to load provider";
  }
  try {
    const res = await fetch("/api/provider-nodes", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.nodes)) throw new Error("Invalid provider nodes response");
    customNodes.value = data.nodes;
  } catch (e) {
    customNodes.value = [];
    catalogError.value = catalogError.value || (e?.message || "Failed to load provider");
  } finally {
    catalogLoading.value = false;
  }
}

const NONE_PROXY_POOL_VALUE = "__none__";

const route = useRoute();
// ponytail: routing dinamis kind/id dibaca dari route params Vue (pola halaman tetangga [kind]/page.vue useRoute); provider tak dikenal -> fallback provider pertama yang cocok dengan kind bila ada, bukan notFound asal.
const routeKind = computed(() => String(route.params.kind || ""));
const routeId = computed(() => String(route.params.id || ""));
const kindConfig = computed(() => KIND_CONFIGS.find((k) => k.id === routeKind.value) || KIND_CONFIGS[0]);
const isCustom = computed(() => routeId.value.startsWith("custom-embedding-") && routeKind.value === "embedding");

const builtInProvider = computed(() => catalogProviders.value.find((p) => p.id === routeId.value) || null);
const customNode = computed(() => (isCustom.value ? customNodes.value.find((n) => n && String(n.id) === routeId.value) || null : null));
const provider = computed(() => {
  if (isCustom.value) {
    const n = customNode.value;
    return n ? { id: n.id, name: n.name || "Custom Embedding", prefix: n.prefix || "", color: n.color || "#6366F1", textIcon: (n.name || "CE").slice(0, 2).toUpperCase() } : null;
  }
  return builtInProvider.value;
});
const providerNotFound = computed(() => !catalogLoading.value && !provider.value);
const kinds = computed(() => (isCustom.value ? ["embedding"] : provider.value?.serviceKinds ?? []));
const loginProviderId = computed(() =>
  !isCustom.value && WEB_LOGIN_PROVIDER_IDS.has(routeId.value) ? routeId.value : null,
);
const kindNoticeText = computed(() => (!isCustom.value ? provider.value?.kindNotice?.[routeKind.value] : undefined));
const providerNoticeText = computed(() =>
  !isCustom.value && provider.value?.notice?.text && !provider.value?.deprecated ? provider.value.notice.text : undefined,
);
const providerInfoConfig = computed(() => {
  const p = provider.value;
  if (!p) return null;
  const kind = routeKind.value;
  if (kind === "webFetch") return p.fetchConfig;
  if (kind === "tts") return p.ttsConfig;
  if (kind === "stt") return p.sttConfig;
  if (kind === "embedding") return p.embeddingConfig;
  if (kind === "systemone") return p.systemoneConfig;
  return p.searchConfig || (p.searchViaChat ? { mode: "chat-completions", defaultModel: p.searchViaChat?.defaultModel, pricingUrl: p.searchViaChat?.pricingUrl, freeTier: p.searchViaChat?.freeTier } : null);
});
// ponytail: ProviderInfoCard hanya bila katalog backend membawa *Config nyata.
const showProviderInfo = computed(() => !isCustom.value && !!provider.value);

// NoAuthProxyCard shared dipakai langsung (di bawah). ponytail: state lokal proxyPoolId/rotateStrategy di halaman ini (penyimpanan proxy ada di halaman proxy-pools); opsi pool dari GET /api/proxy-pools nyata.
const showEditCustomEmbedding = ref(false);
const proxyPoolId = ref(NONE_PROXY_POOL_VALUE);
const rotateStrategy = ref("none");
const proxyPools = ref([]);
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
  } catch (e) {
    proxyPools.value = [];
    catalogError.value = catalogError.value || (e?.message || "Failed to load proxy pools");
  }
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
  } catch { /* ponytail: fallback ke ConnectionsCard shared bila /api/connections gagal. */ }
}
onMounted(() => { loadCatalogAndNodes(); loadProxyPools(); loadDetailConnections(); });

// ponytail: Delete custom node nyata DELETE /api/provider-nodes/{id}.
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
</script>

<template>
  <div class="flex flex-col gap-8">
    <p v-if="catalogLoading" class="rounded-lg border border-border px-3 py-2 text-sm text-text-muted">Loading provider...</p>
    <p v-else-if="catalogError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ catalogError }}</p>
    <p v-else-if="providerNotFound" class="rounded-lg border border-border px-3 py-2 text-sm text-text-muted">Provider not found</p>
    <template v-else>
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
            <Badge v-if="isCustom" variant="default" size="sm">Custom · {{ provider.prefix }}</Badge>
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
    <Card v-else-if="routeKind === 'stt' && OAUTH_PROVIDER_IDS.has(routeId)">
      <p class="text-sm text-text-muted mb-3">This service shares your existing OAuth connections.</p>
      <RouterLink :to="`/dashboard/providers/${routeId}`" class="text-primary hover:underline">Manage OAuth connections →</RouterLink>
    </Card>
    <!-- ponytail: daftar koneksi nyata dari GET /api/connections dirender lokal bila ada; selain itu ConnectionsCard shared (fetch sendiri). -->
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
      :provider-alias-override="isCustom ? provider.prefix : undefined"
    />

    <ProviderInfoCard v-if="showProviderInfo && providerInfoConfig" :config="providerInfoConfig" :provider="provider" :title="`${kindConfig.label} Config`" />
    <AddCustomEmbeddingModal :is-open="showEditCustomEmbedding" :node="{ name: provider.name, prefix: provider.prefix, baseUrl: provider.baseUrl || '' }" @close="showEditCustomEmbedding = false" @update:is-open="(v) => (showEditCustomEmbedding = v)" />

    <EmbeddingExampleCard v-if="routeKind === 'embedding'" :provider-id="routeId" :custom-alias="isCustom ? provider.prefix : undefined" />
    <TtsExampleCard v-if="routeKind === 'tts'" :provider-id="routeId" />
    <SttExampleCard v-if="routeKind === 'stt' && !isCustom" :provider-id="routeId" />
    <GenericExampleCard v-if="!isCustom && KIND_EXAMPLE_CONFIG[routeKind]" :provider-id="routeId" :kind="routeKind" />
    </template>
  </div>
</template>
