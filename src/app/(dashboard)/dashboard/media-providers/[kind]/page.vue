<!-- ponytail: port visual 1:1 dari 9router src/app/(dashboard)/dashboard/media-providers/[kind]/page.js. Static display only: connections/combos/custom nodes dari konstanta lokal; toggle hanya state lokal; tombol API disabled no-op. -->
<script setup>
import { computed, ref, watch } from "vue";
import { RouterLink, useRoute, useRouter } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Toggle from "@/shared/components/Toggle.vue";

// Media provider kinds — salin dari 9router src/shared/constants/providers.js:75-86
const MEDIA_PROVIDER_KINDS = [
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

// Kinds that support combos (currently disabled for image/tts — temporarily hidden).
const COMBO_KINDS = new Set([]);
const COMBO_BASE_NAMES = { image: "image-combo", tts: "tts-combo" };

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { id: "openrouter", name: "OpenRouter", color: "#F97316", textIcon: "OR", priority: 10, serviceKinds: ["llm", "embedding", "tts", "imageToText", "video", "systemone"], previewConnections: [{ id: "conn-openrouter-1", testStatus: "active", isActive: true }] },
  { id: "openai", name: "OpenAI", color: "#10A37F", textIcon: "OA", priority: 30, serviceKinds: ["llm", "embedding", "tts", "stt", "image", "imageToText", "webSearch"], previewConnections: [{ id: "conn-openai-1", testStatus: "active", isActive: true }, { id: "conn-openai-2", testStatus: "error", isActive: true }] },
  { id: "gemini", name: "Gemini", color: "#4285F4", textIcon: "GE", priority: 50, serviceKinds: ["llm", "embedding", "image", "imageToText", "webSearch", "tts", "stt"], previewConnections: [{ id: "conn-gemini-1", testStatus: "error", isActive: true }] },
  { id: "voyage-ai", name: "Voyage AI", color: "#0EA5E9", textIcon: "VG", priority: 40, serviceKinds: ["embedding"] },
  { id: "together", name: "Together AI", color: "#0F6FFF", textIcon: "TG", priority: 60, serviceKinds: ["llm", "embedding"] },
  { id: "mistral", name: "Mistral", color: "#FF7000", textIcon: "MI", priority: 80, serviceKinds: ["llm", "imageToText", "embedding"] },
  { id: "codex", name: "OpenAI Codex", color: "#3B82F6", priority: 30, serviceKinds: ["llm", "image", "stt"], previewConnections: [{ id: "conn-codex-1", testStatus: "success", isActive: false }] },
  { id: "black-forest-labs", name: "Black Forest Labs", color: "#111827", textIcon: "BF", priority: 50, serviceKinds: ["image"] },
  { id: "edge-tts", name: "Edge TTS", color: "#0078D4", textIcon: "ET", priority: 5, noAuth: true, serviceKinds: ["tts"] },
  { id: "elevenlabs", name: "ElevenLabs", color: "#6C47FF", textIcon: "EL", serviceKinds: ["tts", "stt"] },
  { id: "deepgram", name: "Deepgram", color: "#13EF93", textIcon: "DG", priority: 20, serviceKinds: ["stt"] },
  { id: "groq", name: "Groq", color: "#F55036", textIcon: "GQ", priority: 60, serviceKinds: ["llm", "imageToText", "stt"], previewConnections: [{ id: "conn-groq-1", testStatus: "active", isActive: true }] },
  { id: "anthropic", name: "Anthropic", color: "#D97757", textIcon: "AN", priority: 30, serviceKinds: ["llm", "imageToText"] },
  { id: "xai", name: "xAI (Grok)", color: "#1DA1F2", textIcon: "XA", priority: 280, serviceKinds: ["llm", "imageToText", "webSearch", "image", "video", "stt", "tts"] },
  { id: "vertex", name: "Vertex AI", color: "#4285F4", textIcon: "VX", priority: 40, serviceKinds: ["llm", "imageToText", "video"] },
  { id: "ollama-local", name: "Ollama Local", color: "#ffffffff", textIcon: "OL", priority: 50, serviceKinds: ["llm", "systemone", "tts", "embedding"] },
  { id: "opencode", name: "OpenCode Free", color: "#E87040", textIcon: "OC", priority: 40, noAuth: true, serviceKinds: ["llm", "systemone"] },
];

const route = useRoute();
const router = useRouter();
const kind = computed(() => String(route.params.kind || "embedding"));

// ponytail: koneksi preview diturunkan dari previewProviders (field previewConnections); toggle hanya mengubah state lokal ini.
const connections = ref(previewProviders.flatMap((p) => (p.previewConnections || []).map((c) => ({ ...c, provider: p.id }))));
// ponytail: combos/customNodes lokal kosong menggantikan respons API asal pada static preview.
const customNodes = ref([]);
const combos = ref([]);
const showAddCustomEmbedding = ref(false);

const DEFAULT_BASE_URL = "https://api.openai.com/v1";
const customForm = ref({ name: "", prefix: "", baseUrl: DEFAULT_BASE_URL });
const checkKey = ref("");
const checkModelId = ref("");

// ponytail: logika getProvidersByKind asal diterapkan ke konstanta lokal previewProviders (pengganti katalog AI_PROVIDERS asal).
function getProvidersByKind(kindVal) {
  return previewProviders
    .filter((p) => {
      const kinds = p.serviceKinds ?? ["llm"];
      if (!kinds.includes(kindVal)) return false;
      if (p.hidden) return false;
      if (p.hiddenKinds?.includes(kindVal)) return false;
      return true;
    })
    .sort((a, b) => (a.priority ?? a.mediaPriority ?? 999) - (b.priority ?? b.mediaPriority ?? 999));
}

function getEffectiveStatus(conn) {
  const isCooldown = Object.entries(conn).some(
    ([k, v]) => k.startsWith("modelLock_") && v && new Date(v).getTime() > Date.now(),
  );
  return conn.testStatus === "unavailable" && !isCooldown ? "active" : conn.testStatus;
}

function providerStats(providerId) {
  const providerConns = connections.value.filter((c) => c.provider === providerId);
  const connected = providerConns.filter((c) => { const s = getEffectiveStatus(c); return s === "active" || s === "success"; }).length;
  const error = providerConns.filter((c) => { const s = getEffectiveStatus(c); return s === "error" || s === "expired" || s === "unavailable"; }).length;
  const total = providerConns.length;
  const allDisabled = total > 0 && providerConns.every((c) => c.isActive === false);
  return { connected, error, total, allDisabled };
}

function iconBg(provider) {
  return provider.color?.length > 7 ? provider.color : `${provider.color ?? "#888"}15`;
}

function comboPid(entry) {
  return typeof entry === "string" ? entry.split("/")[0] : "";
}
function comboInfo(entry) {
  const pid = comboPid(entry);
  return previewProviders.find((p) => p.id === pid) || {};
}

// ponytail: toggle provider asal memperbarui isActive lewat API; static preview -> hanya state lokal connections.
function handleToggleProvider(providerId, newActive) {
  connections.value = connections.value.map((c) => (c.provider === providerId ? { ...c, isActive: newActive } : c));
}

// ponytail: Create Combo asal membuat combo lewat API lalu membuka detailnya; static preview -> tombol disabled no-op, tidak ada navigasi atau sukses palsu.
function noop() {}

function openCustomEmbedding() {
  customForm.value = { name: "", prefix: "", baseUrl: DEFAULT_BASE_URL };
  checkKey.value = "";
  checkModelId.value = "";
  showAddCustomEmbedding.value = true;
}
function closeCustomEmbedding() {
  showAddCustomEmbedding.value = false;
}

// webSearch/webFetch listing pages are merged into /web
watch(
  kind,
  (value) => {
    if (value === "webSearch" || value === "webFetch") {
      router.replace("/dashboard/media-providers/web");
    }
  },
  { immediate: true },
);

const kindConfig = computed(() => MEDIA_PROVIDER_KINDS.find((k) => k.id === kind.value));
const isEmbedding = computed(() => kind.value === "embedding");
const supportsCombo = computed(() => COMBO_KINDS.has(kind.value));
const providers = computed(() => getProvidersByKind(kind.value));
const kindCombos = computed(() => combos.value.filter((c) => c.kind === kind.value));

// Map custom nodes to card shape (asal: nodes bertipe custom-embedding)
const customProviders = computed(() =>
  customNodes.value
    .filter((n) => n.type === "custom-embedding")
    .map((n) => ({
      id: n.id,
      name: n.name || "Custom Embedding",
      color: "#6366F1",
      textIcon: "CE",
    })),
);
const allProviders = computed(() => [
  ...providers.value.map((p) => ({ ...p, _isCustom: false })),
  ...customProviders.value.map((p) => ({ ...p, _isCustom: true })),
]);
</script>

<template>
  <div class="flex flex-col gap-6">
    <div v-if="isEmbedding || supportsCombo" class="flex items-center justify-end gap-2">
      <Button v-if="supportsCombo" size="sm" icon="add" disabled @click="noop">Create Combo</Button>
      <Button v-if="isEmbedding" size="sm" icon="add" @click="openCustomEmbedding">Add Custom Embedding</Button>
    </div>

    <!-- ComboList -->
    <div v-if="supportsCombo && kindCombos.length > 0" class="flex flex-col gap-2">
      <RouterLink v-for="combo in kindCombos" :key="combo.id" :to="`/dashboard/media-providers/combo/${combo.id}`">
        <Card padding="xs" class-name="hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors cursor-pointer">
          <div class="flex min-w-0 items-center gap-3">
            <span class="material-symbols-outlined text-primary text-[18px]">layers</span>
            <code class="text-sm font-mono font-medium flex-1 truncate">{{ combo.name }}</code>
            <div class="flex flex-wrap items-center gap-1 sm:shrink-0">
              <div
                v-for="(entry, i) in combo.models.slice(0, 6)"
                :key="`${entry}-${i}`"
                :title="comboInfo(entry).name || entry"
                class="size-5 rounded flex items-center justify-center"
                :style="{ backgroundColor: `${comboInfo(entry).color ?? '#888'}15` }"
              >
                <ProviderIcon
                  :src="`/providers/${comboPid(entry)}.png`"
                  :alt="comboInfo(entry).name || comboPid(entry)"
                  :size="18"
                  class-name="object-contain rounded max-w-[18px] max-h-[18px]"
                  :fallback-text="comboInfo(entry).textIcon || comboPid(entry).slice(0, 2).toUpperCase()"
                  :fallback-color="comboInfo(entry).color"
                />
              </div>
              <span v-if="combo.models.length > 6" class="text-[10px] text-text-muted ml-1">+{{ combo.models.length - 6 }}</span>
            </div>
            <span class="text-[11px] text-text-muted shrink-0">{{ combo.models.length }}</span>
            <span class="material-symbols-outlined text-text-muted text-[16px]">chevron_right</span>
          </div>
        </Card>
      </RouterLink>
    </div>

    <div
      v-if="allProviders.length === 0"
      class="text-center py-12 border border-dashed border-border rounded-xl text-text-muted text-sm"
    >
      No providers support <strong>{{ kindConfig?.label }}</strong> yet.
    </div>
    <div v-else class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
      <div v-for="provider in allProviders" :key="provider.id" class="group relative">
        <RouterLink :to="`/dashboard/media-providers/${kind}/${provider.id}`" class="block">
          <Card
            padding="xs"
            :class-name="`h-full hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${providerStats(provider.id).allDisabled ? 'opacity-50' : ''}`"
          >
            <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
              <div class="flex min-w-0 items-center gap-3">
                <div
                  class="size-8 rounded-lg flex items-center justify-center shrink-0"
                  :style="{ backgroundColor: iconBg(provider) }"
                >
                  <ProviderIcon
                    :src="`/providers/${provider.id}.png`"
                    :alt="provider.name"
                    :size="30"
                    class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]"
                    :fallback-text="provider.textIcon || provider.id.slice(0, 2).toUpperCase()"
                    :fallback-color="provider.color"
                  />
                </div>
                <div class="min-w-0">
                  <h3 class="font-semibold text-sm">{{ provider.name }}</h3>
                  <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                    <Badge v-if="provider._isCustom" variant="default" size="sm">Custom</Badge>
                    <Badge v-if="provider.noAuth" variant="success" size="sm">Ready</Badge>
                    <Badge v-else-if="providerStats(provider.id).allDisabled" variant="default" size="sm">Disabled</Badge>
                    <span v-else-if="providerStats(provider.id).total === 0" class="text-xs text-text-muted">No connections</span>
                    <template v-else>
                      <Badge v-if="providerStats(provider.id).connected > 0" variant="success" size="sm" dot>{{ providerStats(provider.id).connected }} Connected</Badge>
                      <Badge v-if="providerStats(provider.id).error > 0" variant="error" size="sm" dot>{{ providerStats(provider.id).error }} Error</Badge>
                      <Badge v-if="providerStats(provider.id).connected === 0 && providerStats(provider.id).error === 0" variant="default" size="sm">{{ providerStats(provider.id).total }} Added</Badge>
                    </template>
                  </div>
                </div>
              </div>
            </div>
          </Card>
        </RouterLink>
        <div
          v-if="providerStats(provider.id).total > 0"
          class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
        >
          <Toggle
            size="sm"
            :checked="!providerStats(provider.id).allDisabled"
            :title="providerStats(provider.id).allDisabled ? 'Enable provider' : 'Disable provider'"
            @change="handleToggleProvider(provider.id, providerStats(provider.id).allDisabled)"
          />
        </div>
      </div>
    </div>

    <!-- ponytail: AddCustomEmbeddingModal shared belum terport Vue (masih stub .rs); struktur modal lokal di bawah meniru asal src/shared/components/AddCustomEmbeddingModal.js memakai Modal/Input/Button/Badge terport. -->
    <Modal v-if="isEmbedding" :is-open="showAddCustomEmbedding" title="Add Custom Embedding" @close="closeCustomEmbedding">
      <div class="flex flex-col gap-4">
        <Input
          v-model="customForm.name"
          label="Name"
          placeholder="Voyage AI"
          hint="Required. A friendly label for this embedding provider."
        />
        <Input
          v-model="customForm.prefix"
          label="Prefix"
          placeholder="voyage"
          hint="Required. Used as the provider prefix for model IDs (e.g. voyage/voyage-3)."
        />
        <Input
          v-model="customForm.baseUrl"
          label="Base URL"
          placeholder="https://api.voyageai.com/v1"
          hint="Most embedding APIs are OpenAI-compatible: Voyage, Cohere, Jina, Mistral, Together..."
        />
        <Input v-model="checkKey" label="API Key (for Check)" type="password" />
        <Input
          v-model="checkModelId"
          label="Model ID (for Check)"
          placeholder="e.g. voyage-3, embed-english-v3.0, text-embedding-3-small"
          hint="Required for validation. Will send a test embeddings request."
        />
        <div class="flex items-center gap-3">
          <!-- ponytail: Check asal memanggil API validasi; static preview -> tombol Check disabled no-op. -->
          <Button variant="secondary" disabled @click="noop">Check</Button>
        </div>
        <div class="flex gap-2">
          <!-- ponytail: Create asal memanggil API provider-nodes; static preview -> tombol Create disabled no-op, tidak menampilkan sukses palsu. -->
          <Button full-width disabled @click="noop">Create</Button>
          <Button variant="ghost" full-width @click="closeCustomEmbedding">Cancel</Button>
        </div>
      </div>
    </Modal>
  </div>
</template>
