<!-- ponytail: port 1:1 dari 9router mitm/MitmPageClient.js. Providers GET /api/providers, keys GET /api/keys, aliases GET /api/models/alias, cloud GET /api/settings — semua nyata; gagal fetch pertahankan kosong seperti asal (catch ignore). -->
<script setup>
import { computed, onMounted, ref } from "vue";
import { MITM_TOOLS } from "../cli-tools/cliToolsData.vue";
import MitmServerCard from "../cli-tools/components/MitmServerCard.vue";
import MitmToolCard from "../cli-tools/components/MitmToolCard.vue";

const connections = ref([]);
const apiKeys = ref([]);
const modelAliases = ref({});
const cloudEnabled = ref(false);

const expandedTool = ref(null);
const mitmStatus = ref({ running: false, certExists: false, certTrusted: false, dnsStatus: {}, hasCachedPassword: false, needsSudoPassword: true, isWin: false });

const mitmTools = Object.entries(MITM_TOOLS);
const activeProviders = computed(() => connections.value.filter((c) => c.isActive !== false));
const hasActiveProviders = computed(() => activeProviders.value.length > 0);

function toggleTool(toolId) {
  expandedTool.value = expandedTool.value === toolId ? null : toolId;
}

function onDnsChange(data) {
  if (data?.dnsStatus) mitmStatus.value = { ...mitmStatus.value, dnsStatus: data.dnsStatus };
}

onMounted(async () => {
  try {
    const res = await fetch("/api/providers", { credentials: "same-origin" });
    if (res.ok) connections.value = (await res.json()).connections || [];
  } catch { /* ignore seperti asal */ }
  try {
    const res = await fetch("/api/keys", { credentials: "same-origin" });
    if (res.ok) apiKeys.value = (await res.json()).keys || [];
  } catch { /* ignore seperti asal */ }
  try {
    const res = await fetch("/api/models/alias", { credentials: "same-origin" });
    if (res.ok) modelAliases.value = (await res.json()).aliases || {};
  } catch { /* ignore seperti asal */ }
  try {
    const res = await fetch("/api/settings", { credentials: "same-origin" });
    if (res.ok) cloudEnabled.value = !!(await res.json()).cloudEnabled;
  } catch { /* ignore seperti asal */ }
});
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
      :api-keys="apiKeys"
      :cloud-enabled="cloudEnabled"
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
        :api-keys="apiKeys"
        :active-providers="activeProviders"
        :has-active-providers="hasActiveProviders"
        :model-aliases="modelAliases"
        :cloud-enabled="cloudEnabled"
        @toggle="toggleTool(toolId)"
        @dns-change="onDnsChange"
      />
    </div>
  </div>
</template>
