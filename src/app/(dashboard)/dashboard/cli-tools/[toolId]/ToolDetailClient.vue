<!-- ponytail: port visual 1:1 dari 9router cli-tools/[toolId]/ToolDetailClient.js. Providers/settings/tunnel/keys asal di-fetch — di slice statis dipakai konstanta lokal (previewProviders/previewApiKeys, baseUrl localhost, tunnel/tailscale off). CardSkeleton loading asal diganti render langsung kartu tool. Copilot/Antigravity tidak direferensikan ToolDetailClient asal (hanya barrel) — AntigravityToolCard tetap terport sebagai komponen. -->
<script setup>
import { computed, ref } from "vue";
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
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];

const props = defineProps({
  toolId: { type: String, default: undefined },
  machineId: { type: String, default: undefined },
});

const tool = computed(() => CLI_TOOLS[props.toolId] || null);
const modelMappings = ref({});

function handleModelMappingChange(alias, target) {
  modelMappings.value = {
    ...modelMappings.value,
    [props.toolId]: { ...(modelMappings.value[props.toolId] || {}), [alias]: target },
  };
}

const commonProps = computed(() => ({
  tool: tool.value,
  isExpanded: true,
  baseUrl: "http://localhost:20128",
  apiKeys: previewApiKeys,
  tunnelEnabled: false,
  tunnelPublicUrl: "",
  tailscaleEnabled: false,
  tailscaleUrl: "",
  activeProviders: previewProviders,
  hasActiveProviders: true,
  cloudEnabled: false,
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
  </div>
</template>
