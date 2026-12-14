<!-- ponytail: port visual 1:1 dari 9router cli-tools/components/MitmServerCard.js. Status MITM statis Stopped; Start/Stop/Trust Cert asal memanggil API + spawn proses — dibuat disabled/no-op di slice statis (jangan spawn, jangan sukses palsu). Modal sudo/port-443 dirender setara tapi Confirm/Kill & Start disabled. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewStatus = { running: false, certExists: false, certTrusted: false, isWin: false, isAdmin: true, needsSudoPassword: true, hasCachedPassword: false };
const previewApiKeys = [{ id: "key-1", key: "sk_9router", name: "Default" }];

const props = defineProps({
  apiKeys: { type: Array, default: () => [] },
  cloudEnabled: { type: Boolean, default: false },
});

defineEmits(["statusChange"]);

const status = ref(previewStatus);
const mitmRouterBaseUrl = ref("http://localhost:20128");
const selectedApiKey = ref(previewApiKeys[0].key);

const isRunning = computed(() => status.value.running);
const headerSteps = computed(() => [
  { label: "Cert", ok: status.value.certExists },
  { label: "Trusted", ok: status.value.certTrusted },
  { label: "Server", ok: isRunning.value },
]);

// ponytail: Start/Stop/Trust asal memanggil API MITM — disabled/no-op di slice statis.
function noopServerAction() {}
</script>

<template>
  <Card padding="sm" class="border-primary/20 bg-primary/5">
    <div class="flex flex-col gap-3">
      <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <span class="material-symbols-outlined text-primary text-[20px]">security</span>
          <span class="font-semibold text-sm text-text-main">MITM Server</span>
          <Badge v-if="isRunning" variant="success" size="sm">Running</Badge>
          <Badge v-else variant="default" size="sm">Stopped</Badge>
        </div>
        <div class="flex flex-wrap items-center gap-1 text-xs text-text-muted">
          <span v-for="step in headerSteps" :key="step.label" :class="`flex items-center gap-0.5 px-1.5 py-0.5 rounded ${step.ok ? 'text-green-700' : 'text-text-muted'}`">
            <span class="material-symbols-outlined text-[12px]">{{ step.ok ? "check_circle" : "cancel" }}</span>
            {{ step.label }}
          </span>
        </div>
      </div>

      <div class="px-2 py-2 rounded-lg bg-surface/50 border border-border/50 flex flex-col gap-2">
        <p class="text-[11px] text-text-muted leading-relaxed">
          <span class="font-medium text-text-main">Purpose:</span> Use Antigravity IDE &amp; GitHub Copilot → with ANY provider/model from 9Router
        </p>
        <p class="text-[11px] text-text-muted leading-relaxed">
          <span class="font-medium text-text-main">How it works:</span> Antigravity/Copilot IDE request → DNS redirect to localhost:443 → MITM proxy intercepts → 9Router → response to Antigravity/Copilot
        </p>
      </div>

      <div class="flex flex-col gap-2">
        <div class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">9Router Base URL</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <input
            v-model="mitmRouterBaseUrl"
            type="text"
            placeholder="http://localhost:20128"
            class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 disabled:opacity-50"
          />
        </div>
        <div class="grid gap-1 sm:grid-cols-[8rem_auto_1fr] sm:items-center sm:gap-2">
          <span class="text-xs font-medium text-text-muted sm:text-right">API Key</span>
          <span class="material-symbols-outlined hidden text-text-muted sm:inline" style="font-size: 14px">arrow_forward</span>
          <input
            v-model="selectedApiKey"
            type="text"
            list="mitm-api-keys"
            :placeholder="cloudEnabled ? 'Enter or pick API key' : 'sk_9router (default)'"
            class="h-9 flex-1 min-w-0 rounded-full px-3 text-xs text-text-main lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25"
          />
          <datalist id="mitm-api-keys">
            <option v-for="key in (apiKeys.length ? apiKeys : previewApiKeys)" :key="key.id" :value="key.key">{{ key.name || key.key }}</option>
          </datalist>
        </div>
      </div>

      <div class="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center">
        <!-- ponytail: Start/Stop Server asal memanggil API MITM + spawn proses — disabled di slice statis. -->
        <button type="button" disabled title="MITM Server belum tersedia di preview statis" class="flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/30 bg-primary/10 px-4 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/20 disabled:opacity-50 sm:w-auto sm:py-1.5" @click="noopServerAction">
          <span class="material-symbols-outlined text-[16px]">play_circle</span>
          Start Server
        </button>
      </div>
    </div>
  </Card>
</template>
