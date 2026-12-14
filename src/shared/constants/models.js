// ponytail: static preview; asal re-export dari open-sse/config/providerModels.js yang belum terport, diganti stub kosong aman dengan signature sama.
export const PROVIDER_MODELS = {};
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

// Legacy AI_MODELS for backward compatibility
export const AI_MODELS = Object.entries(MODELS).flatMap(([alias, models]) =>
  models.map(m => ({ provider: alias, model: m.id, name: m.name }))
);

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
