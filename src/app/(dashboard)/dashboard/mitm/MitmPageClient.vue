<!-- ponytail: port 1:1 dari 9router mitm/MitmPageClient.js, sama seperti Leptos mitm.rs. baseUrl dari GET /api/settings (di MitmServerCard); status MITM hardcoded stopped (serverRunning=false, dnsActive=false) karena backend belum punya route MITM — Start/Trust/DNS fail-closed disabled. Providers/keys dari konstanta lokal. Accordion expand tool lokal dipertahankan. -->
<script setup>
import { ref } from "vue";
import { MITM_TOOLS } from "../cli-tools/cliToolsData.vue";
import MitmServerCard from "../cli-tools/components/MitmServerCard.vue";
import MitmToolCard from "../cli-tools/components/MitmToolCard.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "anthropic", name: "Anthropic", isActive: true },
  { provider: "openai", name: "OpenAI (Codex)", isActive: true },
  { provider: "gemini", name: "Gemini", isActive: true },
  { provider: "opencode", name: "OpenCode Zen", isActive: true },
];
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];

const expandedTool = ref(null);
const mitmStatus = ref({ running: false, certExists: false, certTrusted: false, dnsStatus: {}, hasCachedPassword: false, needsSudoPassword: true, isWin: false });

const mitmTools = Object.entries(MITM_TOOLS);

function toggleTool(toolId) {
  expandedTool.value = expandedTool.value === toolId ? null : toolId;
}
</script>

<template>
  <div class="flex w-full flex-col gap-6">
    <div class="flex items-start gap-2 px-3 py-2 rounded-[12px] bg-amber-500/10 border border-amber-500/30">
      <span aria-hidden="true" class="material-symbols-outlined text-[16px] text-amber-600 dark:text-amber-400 mt-0.5 shrink-0">warning</span>
      <p class="text-xs text-amber-600 dark:text-amber-300 leading-relaxed">
        MITM intercepts HTTPS traffic of IDE tools (Antigravity, GitHub Copilot, Kiro) via local CA to redirect requests to your providers. May violate ToS → account ban. Use at your own risk.
      </p>
    </div>

    <MitmServerCard
      :api-keys="previewApiKeys"
      :cloud-enabled="false"
      @status-change="(data) => { mitmStatus = data; }"
    />

    <div class="grid gap-3 sm:gap-4">
      <MitmToolCard
        v-for="[toolId, tool] in mitmTools"
        :key="toolId"
        :tool="tool"
        :is-expanded="expandedTool === toolId"
        :server-running="mitmStatus.running"
        :dns-active="mitmStatus.dnsStatus?.[toolId] || false"
        :has-cached-password="mitmStatus.hasCachedPassword || false"
        :needs-sudo-password="mitmStatus.needsSudoPassword !== false"
        :is-win="mitmStatus.isWin === true"
        :api-keys="previewApiKeys"
        :active-providers="previewProviders"
        :has-active-providers="true"
        :model-aliases="{}"
        :cloud-enabled="false"
        @toggle="toggleTool(toolId)"
      />
    </div>
  </div>
</template>
