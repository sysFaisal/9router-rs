<!-- ponytail: port visual 1:1 dari 9router cli-tools/[toolId]/ToolDetailClient.js. Fetch providers/settings/tunnel/keys asal diganti konstanta preview lokal (previewProviders/previewApiKeys/previewProviderModels/previewProviderAliases); loading awal asal dipertahankan sebagai branch CardSkeleton inert (loading=false, kartu langsung terender). Copilot/Antigravity tidak direferensikan ToolDetailClient asal (hanya barrel) — AntigravityToolCard tetap terport sebagai komponen. -->
<script setup>
import { computed, ref } from "vue";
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

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "anthropic", name: "Anthropic", isActive: true },
  { provider: "openai", name: "OpenAI (Codex)", isActive: true },
  { provider: "gemini", name: "Gemini", isActive: true },
  { provider: "opencode", name: "OpenCode Zen", isActive: true },
];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviderAliases = { anthropic: "cc", openai: "cx", gemini: "gemini", opencode: "opencode" };
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviderModels = {
  anthropic: [
    { id: "claude-sonnet-5", name: "Claude Sonnet 5" },
    { id: "claude-opus-5", name: "Claude Opus 5" },
  ],
  openai: [{ id: "gpt-5.6-sol", name: "GPT 5.6 Sol" }],
  gemini: [{ id: "gemini-3.1-pro", name: "Gemini 3.1 Pro" }],
  opencode: [{ id: "opencode-go", name: "OpenCode Go" }],
};
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCloudUrl = "";
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewBaseUrl = "http://localhost:20128";

const props = defineProps({
  toolId: { type: String, default: undefined },
  machineId: { type: String, default: undefined },
});

const tool = computed(() => CLI_TOOLS[props.toolId] || null);

// ponytail: state preview lokal inert pengganti fetch providers/settings/tunnel/keys asal; toggle hanya state lokal.
const loading = ref(false);
const cloudEnabled = ref(false);
const tunnelEnabled = ref(false);
const tunnelPublicUrl = ref("");
const tailscaleEnabled = ref(false);
const tailscaleUrl = ref("");
const modelMappings = ref({});

function getActiveProviders() {
  return previewProviders.filter((c) => c.isActive !== false);
}

function getAllAvailableModels() {
  const models = [];
  const seenModels = new Set();
  getActiveProviders().forEach((conn) => {
    const alias = previewProviderAliases[conn.provider] || conn.provider;
    const providerModels = previewProviderModels[conn.provider] || [];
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
  if (cloudEnabled.value && previewCloudUrl) return previewCloudUrl;
  return previewBaseUrl;
}

const commonProps = computed(() => ({
  tool: tool.value,
  isExpanded: true,
  baseUrl: getBaseUrl(),
  apiKeys: previewApiKeys,
  tunnelEnabled: tunnelEnabled.value,
  tunnelPublicUrl: tunnelPublicUrl.value,
  tailscaleEnabled: tailscaleEnabled.value,
  tailscaleUrl: tailscaleUrl.value,
  activeProviders: getActiveProviders(),
  hasActiveProviders: hasActiveProviders.value,
  cloudEnabled: cloudEnabled.value,
}));
</script>

<template>
  <div class="mx-auto flex w-full max-w-5xl flex-col gap-4 px-1 sm:px-0">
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
