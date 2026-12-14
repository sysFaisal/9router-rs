<!-- ponytail: port visual dari 9router usage/components/ProviderTopology.js. Asal memakai @xyflow/react (ReactFlow pan/zoom + node/edge kustom) — di slice statis diganti SVG statis setara di file ini: provider mengelilingi 9Router di tengah, edge aktif/last/error/idle + orbs (animateMotion) tetap digambar. Tanpa dependency baru. Interaksi pan/zoom ReactFlow tidak diport (static display only). -->
<script setup>
import { computed } from "vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

// ponytail: static preview; ganti dengan props/data stream asal saat endpoint area ini terport.
const previewProviders = [
  { provider: "claude", name: "Claude" },
  { provider: "codex", name: "Codex" },
  { provider: "gemini", name: "Gemini" },
  { provider: "kiro", name: "Kiro" },
  { provider: "qoder", name: "Qoder" },
  { provider: "opencode", name: "OpenCode" },
];
const previewActive = [{ provider: "claude" }, { provider: "codex" }];

const PROVIDER_CONFIG = {
  claude: { color: "#D97757", name: "Claude", textIcon: "CL" },
  codex: { color: "#10A37F", name: "Codex", textIcon: "CO" },
  gemini: { color: "#4285F4", name: "Gemini", textIcon: "GE" },
  kiro: { color: "#FF9900", name: "Kiro", textIcon: "KI" },
  qoder: { color: "#EC4899", name: "Qoder", textIcon: "QO" },
  opencode: { color: "#6b7280", name: "OpenCode", textIcon: "OC" },
  github: { color: "#000000", name: "GitHub Copilot", textIcon: "GH" },
  antigravity: { color: "#4285F4", name: "Antigravity", textIcon: "AG" },
};

const props = defineProps({
  providers: { type: Array, default: null },
  activeRequests: { type: Array, default: null },
  lastProvider: { type: String, default: "" },
  errorProvider: { type: String, default: "" },
});

const KAME_PARTICLE_COUNT = 6;
const SPARK_COUNT = 5;

const effectiveProviders = computed(() => props.providers ?? previewProviders);
const effectiveActive = computed(() => props.activeRequests ?? previewActive);
const effectiveLast = computed(() => props.lastProvider || "gemini");

const activeSet = computed(() => new Set((effectiveActive.value || []).map((r) => r.provider?.toLowerCase()).filter(Boolean)));
const lastSet = computed(() => new Set(effectiveLast.value ? [effectiveLast.value.toLowerCase()] : []));
const errorSet = computed(() => new Set(props.errorProvider ? [props.errorProvider.toLowerCase()] : []));

function getProviderConfig(providerId) {
  return PROVIDER_CONFIG[providerId] || { color: "#6b7280", name: providerId, textIcon: (providerId || "?").slice(0, 2).toUpperCase() };
}

// Layout ellipse meniru buildLayout asal (rx/ry, sudut mulai atas -π/2 searah jarum jam).
const W = 720;
const H = 432;
const CX = W / 2;
const CY = H / 2;
const NODE_W = 150;
const NODE_H = 44;

const layout = computed(() => {
  const providers = effectiveProviders.value || [];
  const count = providers.length;
  const minRx = ((180 + 24) * count) / (2 * Math.PI);
  const rx = Math.max(260, Math.min(320, minRx));
  const ry = Math.max(150, Math.min(190, rx * 0.55));

  function edgeStyle(active, isLast, isError) {
    if (isError) return { stroke: "#ef4444", strokeWidth: 2.5, opacity: 0.9 };
    if (active) return { stroke: "#22d3ee", strokeWidth: 3.5, opacity: 1 };
    if (isLast) return { stroke: "#f59e0b", strokeWidth: 2, opacity: 0.8 };
    return { stroke: "var(--color-border)", strokeWidth: 1, opacity: 0.6 };
  }

  const nodes = providers.map((p, i) => {
    const config = getProviderConfig(p.provider);
    const pid = (p.provider || "").toLowerCase();
    const active = activeSet.value.has(pid);
    const isLast = !active && lastSet.value.has(pid);
    const isError = !active && errorSet.value.has(pid);
    const angle = count ? -Math.PI / 2 + (2 * Math.PI * i) / count : 0;
    const cx = CX + rx * Math.cos(angle);
    const cy = CY + ry * Math.sin(angle);
    const label = (config.name !== p.provider ? config.name : null) || p.nodeName || p.name || p.provider;
    return {
      id: `provider-${p.provider}`,
      provider: p.provider,
      label,
      color: config.color || "#6b7280",
      textIcon: config.textIcon || (p.provider || "?").slice(0, 2).toUpperCase(),
      active,
      isLast,
      isError,
      x: cx,
      y: cy,
      edge: edgeStyle(active, isLast, isError),
      // Bezier sederhana router->node (origin memakai getBezierPath ReactFlow).
      path: `M ${CX} ${CY} C ${CX + (cx - CX) * 0.35} ${CY}, ${CX + (cx - CX) * 0.35} ${cy}, ${cx} ${cy}`,
    };
  });

  return { nodes, activeCount: activeSet.value.size, powering: activeSet.value.size > 0 };
});
</script>

<template>
  <div class="w-full min-w-0">
    <div class="h-[320px] w-full min-w-0 overflow-hidden rounded-[14px] lg-surface lg-pane-flow sm:h-[480px]">
      <div v-if="!effectiveProviders.length" class="flex h-full items-center justify-center text-text-muted text-sm">
        No providers connected
      </div>
      <svg
        v-else
        :viewBox="`0 0 ${W} ${H}`"
        class="block h-full w-full"
        preserveAspectRatio="xMidYMid meet"
        role="img"
        aria-label="Provider topology"
      >
        <defs>
          <linearGradient
            v-for="n in layout.nodes.filter((x) => x.active)"
            :id="`topology-gradient-${n.id}`"
            gradientUnits="userSpaceOnUse"
            :x1="CX"
            :y1="CY"
            :x2="n.x"
            :y2="n.y"
          >
            <stop offset="0%" stop-color="var(--color-primary)" />
            <stop offset="55%" stop-color="#fbbf24" />
            <stop offset="100%" stop-color="#22d3ee" />
          </linearGradient>
        </defs>

        <template v-for="n in layout.nodes" :key="n.id">
          <g v-if="n.active" class="topology-edge-electric">
            <path :d="n.path" fill="none" :stroke="`url(#topology-gradient-${n.id})`" stroke-width="11" stroke-opacity="0.38" stroke-linecap="round" class="topology-edge-halo" />
            <path :d="n.path" fill="none" :stroke="`url(#topology-gradient-${n.id})`" stroke-width="5" stroke-opacity="0.9" stroke-linecap="round" class="topology-edge-plasma" />
            <path :d="n.path" fill="none" stroke="#f8fafc" stroke-width="2.4" class="topology-edge-kame" />
            <circle
              v-for="i in KAME_PARTICLE_COUNT"
              :key="`${n.id}-p-${i}`"
              :r="i % 2 === 0 ? 4 : 2.5"
              :fill="(i - 1) % 3 === 0 ? '#fde047' : (i - 1) % 3 === 1 ? '#67e8f9' : '#fff'"
              opacity="0.95"
              style="filter: drop-shadow(0 0 4px #22d3ee)"
            >
              <animateMotion :dur="`${0.4 + (i - 1) * 0.08}s`" repeatCount="indefinite" :path="n.path" :begin="`${(i - 1) * 0.09}s`" />
            </circle>
            <circle
              v-for="i in SPARK_COUNT"
              :key="`${n.id}-s-${i}`"
              r="1.8"
              fill="#e0f2fe"
              opacity="0"
            >
              <animate
                attributeName="opacity"
                values="0;1;0;0;1;0"
                :dur="`${0.35 + ((i - 1) % 3) * 0.1}s`"
                :begin="`${(i - 1) * 0.07}s`"
                repeatCount="indefinite"
              />
              <animateMotion :dur="`${0.28 + (i - 1) * 0.05}s`" repeatCount="indefinite" :path="n.path" :begin="`${(i - 1) * 0.11}s`" />
            </circle>
          </g>
          <path
            v-else
            :d="n.path"
            fill="none"
            :stroke="n.edge.stroke"
            :stroke-width="n.edge.strokeWidth"
            :opacity="n.edge.opacity"
          />
        </template>

        <!-- Router center node -->
        <foreignObject :x="CX - 65" :y="CY - 22" width="130" height="44">
          <div
            :class="[
              'flex h-full items-center justify-center rounded-[16px] border px-2',
              layout.powering
                ? 'topology-router-core border-primary bg-gradient-to-br from-primary/25 via-amber-400/20 to-cyan-400/25'
                : 'border-border bg-surface',
            ]"
          >
            <img src="/favicon.svg" alt="9Router" class="mr-2 h-6 w-6" :class="layout.powering ? 'topology-router-icon' : ''" loading="lazy" decoding="async" />
            <span
              class="text-sm font-bold"
              :class="layout.powering ? 'topology-router-label text-primary' : 'text-text-main'"
            >9Router</span>
            <span
              v-if="layout.activeCount > 0"
              class="topology-router-badge ml-2 rounded-full bg-brand-600 px-1.5 py-0.5 text-xs font-bold tabular-nums text-white"
            >{{ layout.activeCount }}</span>
          </div>
        </foreignObject>

        <!-- Provider nodes -->
        <foreignObject
          v-for="n in layout.nodes"
          :key="`${n.id}-node`"
          :x="n.x - NODE_W / 2"
          :y="n.y - NODE_H / 2"
          :width="NODE_W"
          :height="NODE_H"
        >
          <div
            class="flex h-full items-center gap-2.5 rounded-[14px] border bg-surface px-3 transition-[border-color,box-shadow] duration-300"
            :style="{
              borderColor: n.active ? n.color : 'var(--color-border)',
              boxShadow: n.active ? `0 0 0 3px ${n.color}18, 0 0 22px ${n.color}38` : 'none',
            }"
          >
            <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-md" :style="{ backgroundColor: `${n.color}15` }">
              <ProviderIcon
                :src="`/providers/${n.provider}.png`"
                :alt="n.label"
                :size="24"
                class-name="h-6 w-6 rounded-sm object-contain"
                :fallback-text="n.textIcon"
                :fallback-color="n.color"
              />
            </div>
            <span class="truncate text-sm font-medium" :style="{ color: n.active ? n.color : 'var(--color-text-main)' }">{{ n.label }}</span>
            <span class="sr-only">{{ n.active ? "Active" : "Idle" }}</span>
            <span v-if="n.active" class="relative flex h-2 w-2 shrink-0">
              <span class="absolute inline-flex h-full w-full animate-ping rounded-full opacity-60" :style="{ backgroundColor: n.color }" />
              <span class="relative inline-flex h-2 w-2 rounded-full" :style="{ backgroundColor: n.color }" />
            </span>
          </div>
        </foreignObject>
      </svg>
    </div>
    <div class="mt-2 flex flex-wrap items-center gap-3 px-1 text-[11px] text-text-muted">
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-gradient-to-r from-primary to-cyan-400" />Active</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-amber-500" />Last</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-red-500" />Error</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-border" />Idle</span>
    </div>
  </div>
</template>
