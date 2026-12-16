<!-- ponytail: port visual 1:1 dari 9router cli-tools/[toolId]/ToolDetailClient.js. Data nyata: providers GET /api/providers, models GET /api/models + GET /v1/models, keys GET /api/keys, settings GET /api/settings, tunnel GET /api/tunnel/status; gagal fetch -> error apa adanya, katalog kosong. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Loading from "@/shared/components/Loading.vue";
import { CLI_TOOLS } from "../cliToolsData.vue";
import ClaudeToolCard from "../components/ClaudeToolCard.vue";
import CodexToolCard from "../components/CodexToolCard.vue";
import DroidToolCard from "../components/DroidToolCard.vue";
import OpenClawToolCard from "../components/OpenClawToolCard.vue";
import HermesToolCard from "../components/HermesToolCard.vue";
import DefaultToolCard from "../components/DefaultToolCard.vue";
import OpenCodeToolCard from "../components/OpenCodeToolCard.vue";
import CoworkToolCard from "../components/CoworkToolCard.vue";
import ClineToolCard from "../components/ClineToolCard.vue";
import KiloToolCard from "../components/KiloToolCard.vue";
import DeepSeekTuiToolCard from "../components/DeepSeekTuiToolCard.vue";
import JcodeToolCard from "../components/JcodeToolCard.vue";
import GrokBuildToolCard from "../components/GrokBuildToolCard.vue";
import GenericCliToolCard from "../components/GenericCliToolCard.vue";

const props = defineProps({
  toolId: { type: String, default: undefined },
  machineId: { type: String, default: undefined },
});

const tool = computed(() => CLI_TOOLS[props.toolId] || null);

const loading = ref(true);
const loadError = ref("");
const liveProviders = ref([]);
const liveModels = ref([]);
const liveApiKeys = ref([]);
async function loadDetailData() {
  loading.value = true;
  loadError.value = "";
  try {
    const [provRes, keysRes, settingsRes, tunnelRes] = await Promise.all([
      fetch("/api/providers", { credentials: "same-origin" }),
      fetch("/api/keys", { credentials: "same-origin" }),
      fetch("/api/settings", { credentials: "same-origin" }),
      fetch("/api/tunnel/status", { credentials: "same-origin" }),
    ]);
    const provData = await provRes.json().catch(() => null);
    if (!provRes.ok) throw new Error(provData?.error ? String(provData.error) : `HTTP ${provRes.status}`);
    if (!provData || !Array.isArray(provData.connections)) throw new Error("Invalid providers response");
    liveProviders.value = provData.connections;
    const keysData = await keysRes.json().catch(() => null);
    if (!keysRes.ok) throw new Error(keysData?.error ? String(keysData.error) : `HTTP ${keysRes.status}`);
    if (!keysData || !Array.isArray(keysData.keys)) throw new Error("Invalid keys response");
    liveApiKeys.value = keysData.keys;
    const tunnelData = await tunnelRes.json().catch(() => null);
    if (tunnelRes.ok && tunnelData && typeof tunnelData === "object") {
      const tun = tunnelData.tunnel || {};
      const ts = tunnelData.tailscale || {};
      tunnelEnabled.value = tun.enabled === true || tun.running === true;
      tunnelPublicUrl.value = typeof tun.url === "string" ? tun.url : typeof tun.publicUrl === "string" ? tun.publicUrl : "";
      tailscaleEnabled.value = ts.enabled === true || ts.running === true;
      tailscaleUrl.value = typeof ts.url === "string" ? ts.url : "";
    }
    const settingsData = await settingsRes.json().catch(() => null);
    if (settingsRes.ok && settingsData && typeof settingsData === "object") {
      cloudEnabled.value = settingsData.cloudEnabled === true;
    }
    void fetch("/api/models", { credentials: "same-origin" })
      .then(async (modelsRes) => {
        if (!modelsRes.ok) return;
        const modelsData = await modelsRes.json().catch(() => null);
        if (!modelsData || !Array.isArray(modelsData.models)) return;
        const byProvider = {};
        const aliasByProvider = {};
        for (const m of modelsData.models) {
          const pid = String(m?.provider || "").trim();
          const mid = String(m?.model || "").trim();
          if (!pid || !mid) continue;
          const routed = typeof m?.routedModel === "string" ? m.routedModel : "";
          const slash = routed.indexOf("/");
          if (slash > 0) aliasByProvider[pid] = routed.slice(0, slash);
          (byProvider[pid] ||= []).push({ id: mid, name: String(m.name || mid) });
        }
        liveModels.value = byProvider;
        liveAliases.value = aliasByProvider;
      })
      .catch(() => {});

    void fetch("/v1/models", { credentials: "same-origin" })
      .then(async (v1Res) => {
        if (!v1Res.ok) return;
        const v1Data = await v1Res.json().catch(() => null);
        const v1Items = v1Data ? (Array.isArray(v1Data) ? v1Data : Array.isArray(v1Data.data) ? v1Data.data : []) : [];
        if (v1Items.length === 0) return;
        const nextModels = { ...liveModels.value };
        const nextAliases = { ...liveAliases.value };
        for (const item of v1Items) {
          const id = typeof item?.id === "string" ? item.id : "";
          if (!id || !id.includes("/")) continue;
          const [alias, mid] = [id.slice(0, id.indexOf("/")), id.slice(id.indexOf("/") + 1)];
          const pid = typeof item.owned_by === "string" && item.owned_by ? item.owned_by : alias;
          nextAliases[pid] = alias;
          const list = (nextModels[pid] ||= []);
          if (!list.some((m) => m.id === mid)) list.push({ id: mid, name: mid });
        }
        liveModels.value = nextModels;
        liveAliases.value = nextAliases;
      })
      .catch(() => {});
  } catch (e) {
    liveProviders.value = [];
    liveApiKeys.value = [];
    liveModels.value = {};
    loadError.value = e?.message || "Failed to load CLI tool data";
  } finally {
    loading.value = false;
  }
}
const liveAliases = ref({});
const cloudEnabled = ref(false);
const tunnelEnabled = ref(false);
const tunnelPublicUrl = ref("");
const tailscaleEnabled = ref(false);
const tailscaleUrl = ref("");
const modelMappings = ref({});

function getActiveProviders() {
  return liveProviders.value.filter((c) => c.isActive !== false);
}

function getAllAvailableModels() {
  const models = [];
  const seenModels = new Set();
  getActiveProviders().forEach((conn) => {
    const alias = liveAliases.value[conn.provider] || conn.provider;
    const providerModels = liveModels.value[conn.provider] || [];
    providerModels.forEach((m) => {
      const modelValue = `${alias}/${m.id}`;
      if (!seenModels.has(modelValue)) {
        seenModels.add(modelValue);
        models.push({ value: modelValue, label: `${alias}/${m.id}`, provider: conn.provider, alias, connectionName: conn.name, modelId: m.id });
      }
    });
    // ponytail: fallback portan dari asal untuk provider tanpa katalog model statis (prefix/defaultModel/customModels/testStatus dari koneksi).
    if (providerModels.length === 0) {
      const prefix = conn.providerSpecificData?.prefix || alias;
      const fallbackModels = [];
      if (conn.defaultModel) fallbackModels.push({ id: conn.defaultModel, name: conn.defaultModel });
      (conn.providerSpecificData?.customModels || []).forEach((m) => {
        if (m?.id && !fallbackModels.some((f) => f.id === m.id)) fallbackModels.push({ id: m.id, name: m.name || m.id });
      });
      if (fallbackModels.length === 0 && conn.testStatus === "active") {
        fallbackModels.push({ id: "model-id", name: `${prefix}/model-id` });
      }
      fallbackModels.forEach((m) => {
        const modelValue = `${prefix}/${m.id}`;
        if (!seenModels.has(modelValue)) {
          seenModels.add(modelValue);
          models.push({ value: modelValue, label: `${prefix}/${m.id}`, provider: conn.provider, alias: prefix, connectionName: conn.name, modelId: m.id });
        }
      });
    }
  });
  return models;
}

const hasActiveProviders = computed(() => getAllAvailableModels().length > 0);

function handleModelMappingChange(alias, target) {
  if (modelMappings.value[props.toolId]?.[alias] === target) return;
  modelMappings.value = {
    ...modelMappings.value,
    [props.toolId]: { ...(modelMappings.value[props.toolId] || {}), [alias]: target },
  };
}

function getBaseUrl() {
  if (tunnelEnabled.value && tunnelPublicUrl.value) return tunnelPublicUrl.value;
  if (typeof window !== "undefined" && window.location?.origin) return window.location.origin;
  return "";
}

const commonProps = computed(() => ({
  tool: tool.value,
  isExpanded: true,
  baseUrl: getBaseUrl(),
  apiKeys: liveApiKeys.value,
  tunnelEnabled: tunnelEnabled.value,
  tunnelPublicUrl: tunnelPublicUrl.value,
  tailscaleEnabled: tailscaleEnabled.value,
  tailscaleUrl: tailscaleUrl.value,
  activeProviders: getActiveProviders(),
  catalogProviders: getActiveProviders().map((c) => ({ provider: c.provider, name: c.name || c.provider })),
  catalogModels: getAllAvailableModels().map((m) => ({ value: m.value, label: m.label, provider: m.provider })),
  hasActiveProviders: hasActiveProviders.value,
  cloudEnabled: cloudEnabled.value,
}));
onMounted(loadDetailData);
</script>

<template>
  <div class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:px-0">
    <p v-if="loadError && !loading" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ loadError }}</p>
    <router-link to="/dashboard/cli-tools" class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary w-fit">
      <span class="material-symbols-outlined text-[18px]">arrow_back</span>
      Back to CLI Tools
    </router-link>

    <template v-if="!tool">
      <p class="text-sm text-text-muted">Tool not found or disabled.</p>
    </template>
    <template v-else>
      <div class="flex flex-col gap-1">
        <h1 class="text-xl font-semibold text-text-main sm:text-2xl">{{ tool.name }}</h1>
        <p class="text-sm text-text-muted">{{ tool.description }}</p>
      </div>

      <Loading v-if="loading" type="card" />
      <template v-else>
        <ClaudeToolCard v-if="toolId === 'claude'" v-bind="commonProps" :model-mappings="modelMappings[toolId] || {}" @model-mapping-change="handleModelMappingChange" />
        <CodexToolCard v-else-if="toolId === 'codex'" v-bind="commonProps" />
        <OpenCodeToolCard v-else-if="toolId === 'opencode'" v-bind="commonProps" />
        <CoworkToolCard v-else-if="toolId === 'cowork'" v-bind="commonProps" />
        <DroidToolCard v-else-if="toolId === 'droid'" v-bind="commonProps" />
        <OpenClawToolCard v-else-if="toolId === 'openclaw'" v-bind="commonProps" />
        <HermesToolCard v-else-if="toolId === 'hermes'" v-bind="commonProps" />
        <ClineToolCard v-else-if="toolId === 'cline'" v-bind="commonProps" />
        <KiloToolCard v-else-if="toolId === 'kilo'" v-bind="commonProps" />
        <DeepSeekTuiToolCard v-else-if="toolId === 'deepseek-tui'" v-bind="commonProps" />
        <JcodeToolCard v-else-if="toolId === 'jcode'" v-bind="commonProps" />
        <GrokBuildToolCard v-else-if="toolId === 'grok-build'" v-bind="commonProps" />
        <GenericCliToolCard v-else-if="['pi', 'omp', 'crush', 'forge', 'smelt', 'codewhale'].includes(toolId)" v-bind="commonProps" />
        <DefaultToolCard v-else :tool-id="toolId" v-bind="commonProps" />
      </template>
    </template>
  </div>
</template>
