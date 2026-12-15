<!-- ponytail: port 1:1 dari 9router src/shared/components/ProviderIcon.js (+ alias dari utils/providerIcon.js). File .vue baru — stub ProviderIcon.rs di folder yang sama dibiarkan. -->
<script setup>
import { computed, ref } from "vue";

const ICON_ALIASES = {
  "perplexity-agent": "perplexity",
  "gitlab-duo": "gitlab",
  "vercel-ai-gateway": "vercel",
  "ollama-search": "ollama",
  "minimax-code": "minimax",
  "minimax-code-global": "minimax",
  "opencode-zen": "opencode",
  "deepseek-web": "deepseek",
  "muse-web": "muse",
  "gemini-web": "gemini",
  "chatgpt-web": "openai",
  "chatgpt": "openai",
};

const failedIds = new Set();

function normalizeId(providerId) {
  if (!providerId || typeof providerId !== "string") return "";
  return providerId.trim().toLowerCase();
}

function resolveProviderIconId(providerId) {
  const id = normalizeId(providerId);
  if (!id) return "";
  // ponytail: node custom (openai-compatible-*/anthropic-compatible-*) tidak punya file ikon bundled; jangan minta ke server (asli 404 lalu fallback teks). Upgrade path: set ikon custom bila backend menyediakan endpoint ikon node.
  if (id.startsWith("openai-compatible-") || id.startsWith("anthropic-compatible-")) return "";
  if (failedIds.has(id)) return "";
  const aliased = ICON_ALIASES[id] || id;
  if (failedIds.has(aliased)) return "";
  return aliased;
}

function getProviderIconSrc(providerId) {
  const id = resolveProviderIconId(providerId);
  return id ? `/providers/${id}.png` : null;
}

function markProviderIconMissing(providerId) {
  const id = normalizeId(providerId);
  if (id) failedIds.add(id);
  const aliased = ICON_ALIASES[id];
  if (aliased) failedIds.add(aliased);
}

function resolveSrc(src, providerId) {
  if (providerId) return getProviderIconSrc(providerId);
  if (!src) return null;
  const m = String(src).match(/^\/providers\/([^/]+)\.png$/i);
  if (m) return getProviderIconSrc(m[1]);
  return src;
}

const props = defineProps({
  src: { type: String, default: undefined },
  providerId: { type: String, default: undefined },
  alt: { type: String, default: undefined },
  size: { type: Number, default: 32 },
  className: { type: String, default: "" },
  fallbackText: { type: String, default: "?" },
  fallbackColor: { type: String, default: undefined },
});

const errored = ref(false);
const effectiveSrc = computed(() => resolveSrc(props.src, props.providerId));
const showFallback = computed(() => !effectiveSrc.value || errored.value);
const fallbackStyle = computed(() => ({
  width: `${props.size}px`,
  height: `${props.size}px`,
  color: props.fallbackColor,
  fontSize: `${Math.max(10, Math.floor(props.size * 0.38))}px`,
}));

function onError() {
  const m = effectiveSrc.value?.match(/^\/providers\/([^/]+)\.png$/i);
  if (m) markProviderIconMissing(m[1]);
  if (props.providerId) markProviderIconMissing(props.providerId);
  errored.value = true;
}
</script>

<template>
  <span
    v-if="showFallback"
    :class="`inline-flex items-center justify-center font-bold rounded-lg ${className}`.trim()"
    :style="fallbackStyle"
  >
    {{ fallbackText }}
  </span>
  <img
    v-else
    :src="effectiveSrc"
    :alt="alt"
    :width="size"
    :height="size"
    :class="className"
    loading="lazy"
    decoding="async"
    @error="onError"
  />
</template>
