import { ref } from "vue";
// Model catalog nyata dari GET /api/models (registry backend). ponytail:
// providerModels.js asal tidak terport; PROVIDER_MODELS diisi
// loadProviderModels() dari respons backend, bukan stub statis.
export const PROVIDER_MODELS = {};
export const modelsVersion = ref(0);
let modelsPromise = null;

export async function loadProviderModels(force = false) {
  if (!force && Object.keys(PROVIDER_MODELS).length > 0) return PROVIDER_MODELS;
  if (!force && modelsPromise) return modelsPromise;
  modelsPromise = (async () => {
    const res = await fetch("/api/models", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    const items = data && Array.isArray(data.models) ? data.models : null;
    if (!items) throw new Error("Invalid models response");
    for (const k of Object.keys(PROVIDER_MODELS)) delete PROVIDER_MODELS[k];
    for (const k of Object.keys(PROVIDER_ID_TO_ALIAS)) delete PROVIDER_ID_TO_ALIAS[k];
    for (const m of items) {
      const provider = String(m?.provider || "").trim();
      const modelId = String(m?.model || "").trim();
      if (!provider || !modelId) continue;
      const routed = typeof m?.routedModel === "string" ? m.routedModel : "";
      const slash = routed.indexOf("/");
      const alias = (slash > 0 ? routed.slice(0, slash) : "") || provider;
      (PROVIDER_MODELS[alias] ||= []).push({
        id: modelId,
        name: String(m.name || modelId),
        caps: m.caps,
        thinking_levels: m.thinking_levels,
        ...(m.kind ? { kind: m.kind } : {}),
        ...(m.kinds ? { kinds: m.kinds } : {}),
        ...(m.isFree ? { isFree: true } : {}),
      });
      PROVIDER_ID_TO_ALIAS[provider] = alias;
    }
    syncAiModels();
    modelsVersion.value += 1;
    return PROVIDER_MODELS;
  })().catch((err) => {
    modelsPromise = null;
    throw err;
  });
  return modelsPromise;
}
function syncAiModels() {
  const next = Object.entries(PROVIDER_MODELS).flatMap(([alias, models]) =>
    models.map((m) => ({ provider: alias, model: m.id, name: m.name })));
  AI_MODELS.length = 0;
  AI_MODELS.push(...next);
}
export const getProviderModels = (aliasOrId) => PROVIDER_MODELS[aliasOrId] || [];
export const getDefaultModel = (aliasOrId) => PROVIDER_MODELS[aliasOrId]?.[0]?.id || null;
export const isValidModelCore = (aliasOrId, modelId) => (PROVIDER_MODELS[aliasOrId] || []).some((m) => m.id === modelId);
export const findModelName = (aliasOrId, modelId) => (PROVIDER_MODELS[aliasOrId] || []).find((m) => m.id === modelId)?.name || modelId;
export const getModelTargetFormat = () => null;
export const getModelStrip = () => [];
export const PROVIDER_ID_TO_ALIAS = {};
export const getModelsByProviderId = (providerId) => PROVIDER_MODELS[PROVIDER_ID_TO_ALIAS[providerId] || providerId] || [];
export const getModelUpstreamId = (aliasOrId, modelId) => modelId;
export const getModelQuotaFamily = () => null;

import { AI_PROVIDERS, isOpenAICompatibleProvider } from "./providers.js";
const MODELS = PROVIDER_MODELS;

// Providers that accept any model (passthrough)
const PASSTHROUGH_PROVIDERS = new Set(
  Object.entries(AI_PROVIDERS)
    .filter(([, p]) => p.passthroughModels)
    .map(([key]) => key)
);

// Wrap isValidModel with passthrough providers
export function isValidModel(aliasOrId, modelId) {
  if (isOpenAICompatibleProvider(aliasOrId)) return true;
  if (PASSTHROUGH_PROVIDERS.has(aliasOrId)) return true;
  const models = MODELS[aliasOrId];
  if (!models) return false;
  return models.some(m => m.id === modelId);
}

// Legacy AI_MODELS for backward compatibility (diisi loadProviderModels dari backend)
export const AI_MODELS = [];

export const getModelKind = (m, fallback = null) => m?.kind || m?.type || fallback;

// Capacity metadata for UI badges — icon + label + color per capability.
export const CAPACITY_META = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  // search: temporarily hidden (feature not wired yet)
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};

// Realtime STT transport markers accepted on custom models — single source of
// truth across layers: the API whitelist (src/app/api/models/custom/route.js
// sanitizeTransport) and the dashboard transport select
// (providers/[id]/AddCustomModelModal) both import this map, so one new row
// here makes a realtime engine dispatch case (open-sse/handlers/sttCore.js)
// selectable and validated end-to-end. Keys must mirror a sttCore case.
export const STT_TRANSPORT_META = {
  "gemini-live": {
    label: "Gemini Live (realtime socket)",
    desc: "Streams audio over bidiGenerateContent and returns incremental transcription segments",
  },
};

export const STT_TRANSPORTS = Object.freeze(Object.keys(STT_TRANSPORT_META));

export function isSttTransport(transport) {
  if (typeof transport !== "string") return false;
  return Object.prototype.hasOwnProperty.call(STT_TRANSPORT_META, transport.trim());
}
