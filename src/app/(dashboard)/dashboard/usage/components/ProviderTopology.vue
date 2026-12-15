<!-- ponytail: port visual dari 9router usage/components/ProviderTopology.js. Asal memakai @xyflow/react (ReactFlow pan/zoom + node/edge kustom); di Vue diganti SVG dengan view-transform sendiri (pan drag + zoom wheel/pinch/tombol perfasaal) — tanpa dependency baru. Warna/name/textIcon datang dari props parent (katalog backend); tanpa data tampil "No providers connected" jujur. -->
<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

const props = defineProps({
  providers: { type: Array, default: null },
  activeRequests: { type: Array, default: null },
  lastProvider: { type: String, default: "" },
  errorProvider: { type: String, default: "" },
});

const KAME_PARTICLE_COUNT = 6;
const SPARK_COUNT = 5;

const effectiveProviders = computed(() => props.providers ?? []);
const effectiveActive = computed(() => props.activeRequests ?? []);
const effectiveLast = computed(() => props.lastProvider || "");

const activeSet = computed(() => new Set((effectiveActive.value || []).map((r) => r.provider?.toLowerCase()).filter(Boolean)));
const lastSet = computed(() => new Set(effectiveLast.value ? [effectiveLast.value.toLowerCase()] : []));
const errorSet = computed(() => new Set(props.errorProvider ? [props.errorProvider.toLowerCase()] : []));

// ponytail: asal menandai provider yang baru aktif <60 detik sebagai "powering"
// (edge elektrik + glow node); sesudah 60 detik idle. Tick 1 detik hanya jalan
// saat ada request aktif.
const firstActiveAt = ref(new Map());
const nowTick = ref(Date.now());
watch(
  activeSet,
  (set) => {
    const m = new Map(firstActiveAt.value);
    const t = Date.now();
    for (const pid of set) if (!m.has(pid)) m.set(pid, t);
    for (const pid of [...m.keys()]) if (!set.has(pid)) m.delete(pid);
    firstActiveAt.value = m;
  },
  { immediate: true },
);
let tickTimer = null;
watch(
  activeSet,
  (set) => {
    if (tickTimer) { clearInterval(tickTimer); tickTimer = null; }
    if (set.size) tickTimer = setInterval(() => { nowTick.value = Date.now(); }, 1000);
  },
  { immediate: true },
);
onBeforeUnmount(() => { if (tickTimer) { clearInterval(tickTimer); tickTimer = null; } });
const poweredSet = computed(() => {
  void nowTick.value;
  const now = Date.now();
  return new Set([...activeSet.value].filter((pid) => {
    const t = firstActiveAt.value.get(pid);
    return !t || now - t < 60000;
  }));
});

// ponytail: warna/name/textIcon per provider datang dari props parent (katalog
// backend /api/providers/catalog). Tanpa data katalog, fallback netral.
function getProviderConfig(providerId, row) {
  return {
    color: row?.color || "#6b7280",
    name: row?.name || row?.nodeName || providerId,
    textIcon: row?.textIcon || (providerId || "?").slice(0, 2).toUpperCase(),
  };
}

// Layout ellipse persis buildLayout asal: a = max(320, 204*s/2π), i = max(200, 0.55a),
// sudut mulai atas -π/2 searah jarum jam. Kanvas SVG = luasan ellipse + node.
const NODE_W = 170;
const NODE_H = 44;
const ROUTER_W = 120;
const ROUTER_H = 45;

const layout = computed(() => {
  const providers = effectiveProviders.value || [];
  const count = providers.length;
  const a = Math.max(320, (204 * count) / (2 * Math.PI));
  const ell = Math.max(200, 0.55 * a);
  // Origin asal di tengah; offset agar semua node muat di kanvas SVG.
  const W = 2 * a + NODE_W;
  const H = 2 * ell + NODE_H;
  const CX = W / 2;
  const CY = H / 2;

  function edgeStyle(active, isLast, isError, color) {
    if (isError) return { stroke: "#ef4444", strokeWidth: 2.5, opacity: 0.9 };
    if (active) return { stroke: "#22d3ee", strokeWidth: 3.5, opacity: 1 };
    if (isLast) return { stroke: "#f59e0b", strokeWidth: 2, opacity: 0.7 };
    // ponytail: idle = garis tipis warna provider (permintaan user); asal 1px
    // border opacity .3. Upgrade: samakan var(--color-border) bila ingin polos.
    return { stroke: color, strokeWidth: 1.5, opacity: 0.55 };
  }

  const nodes = providers.map((p, i) => {
    const config = getProviderConfig(p.provider, p);
    const pid = (p.provider || "").toLowerCase();
    const active = poweredSet.value.has(pid);
    const isLast = !active && lastSet.value.has(pid);
    const isError = !active && errorSet.value.has(pid);
    const angle = count ? -Math.PI / 2 + (2 * Math.PI * i) / count : 0;
    const cx = CX + a * Math.cos(angle);
    const cy = CY + ell * Math.sin(angle);
    const label = p.nodeName || config.name || p.provider;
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
      edge: edgeStyle(active, isLast, isError, config.color),
      // Bezier sederhana router->node (origin memakai getBezierPath ReactFlow).
      path: `M ${CX} ${CY} C ${CX + (cx - CX) * 0.35} ${CY}, ${CX + (cx - CX) * 0.35} ${cy}, ${cx} ${cy}`,
      clippedPath: (() => {
        // Potong path partikel di tepi node router/provider agar tidak melintasi kotak.
        const dx = cx - CX;
        const dy = cy - CY;
        const dist = Math.hypot(dx, dy) || 1;
        const ux = dx / dist;
        const uy = dy / dist;
        const tRouter = Math.min(ROUTER_W / 2 / Math.abs(ux || 1e-9), ROUTER_H / 2 / Math.abs(uy || 1e-9)) - 6;
        const tNode = Math.min(NODE_W / 2 / Math.abs(ux || 1e-9), NODE_H / 2 / Math.abs(uy || 1e-9)) - 6;
        const sx = CX + ux * tRouter;
        const sy = CY + uy * tRouter;
        const ex = cx - ux * tNode;
        const ey = cy - uy * tNode;
        const c1x = CX + (cx - CX) * 0.35;
        const c2x = c1x;
        const c2y = cy;
        return `M ${sx} ${sy} C ${c1x} ${CY}, ${c2x} ${c2y}, ${ex} ${ey}`;
      })(),
    };
  });

  return { nodes, W, H, CX, CY, activeCount: activeSet.value.size, powering: poweredSet.value.size > 0 };
});

// --- Pan/zoom ReactFlow (asal: panOnDrag, zoomOnScroll/Pinch/DoubleClick,
// minZoom .1, maxZoom 2, fitView padding .2). Tanpa library: viewBox SVG
// dihitung dari state transform {scale, tx, ty} dalam koordinat piksel
// viewport. ponytail: tanpa double-click center; wheel/pinch/tombol cukup.
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 2;
const view = ref({ scale: 1, tx: 0, ty: 0 });
const viewportRef = ref(null);
const svgRef = ref(null);
const isPanning = ref(false);
const fitScale = ref(1);

function clampScale(s) {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, s));
}

function clientToSvg(clientX, clientY) {
  const rect = svgRef.value?.getBoundingClientRect();
  const pr = viewportRef.value?.getBoundingClientRect();
  if (!rect || !pr) return { x: 0, y: 0 };
  return { x: clientX - rect.left, y: clientY - rect.top };
}

function svgPointToWorld(px, py) {
  const { scale, tx, ty } = view.value;
  return { x: (px - tx) / scale, y: (py - ty) / scale };
}

function applyView(next) {
  view.value = { scale: clampScale(next.scale), tx: next.tx, ty: next.ty };
}

function fitView() {
  const pr = viewportRef.value?.getBoundingClientRect();
  if (!pr || !layout.value.W) return;
  const pad = 0.2;
  const s = clampScale(Math.min(pr.width / (layout.value.W * (1 + pad)), pr.height / (layout.value.H * (1 + pad))));
  fitScale.value = s;
  view.value = { scale: s, tx: (pr.width - layout.value.W * s) / 2, ty: (pr.height - layout.value.H * s) / 2 };
}

function zoomAt(clientX, clientY, factor) {
  const p = clientToSvg(clientX, clientY);
  const w = svgPointToWorld(p.x, p.y);
  const scale = clampScale(view.value.scale * factor);
  applyView({ scale, tx: p.x - w.x * scale, ty: p.y - w.y * scale });
}

function zoomBy(factor) {
  const pr = viewportRef.value?.getBoundingClientRect();
  if (!pr) return;
  const svg = svgRef.value?.getBoundingClientRect();
  zoomAt((svg?.left ?? pr.left) + pr.width / 2, (svg?.top ?? pr.top) + pr.height / 2, factor);
}

const pointers = new Map();
let lastPinchDist = 0;

function onPointerDown(e) {
  if (e.button !== undefined && e.button !== 0) return;
  svgRef.value?.setPointerCapture?.(e.pointerId);
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  isPanning.value = true;
  if (pointers.size === 2) {
    const [p1, p2] = [...pointers.values()];
    lastPinchDist = Math.hypot(p1.x - p2.x, p1.y - p2.y);
  }
}

function onPointerMove(e) {
  if (!pointers.has(e.pointerId)) return;
  const prev = pointers.get(e.pointerId);
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size === 1) {
    applyView({ scale: view.value.scale, tx: view.value.tx + (e.clientX - prev.x), ty: view.value.ty + (e.clientY - prev.y) });
  } else if (pointers.size === 2) {
    const [p1, p2] = [...pointers.values()];
    const dist = Math.hypot(p1.x - p2.x, p1.y - p2.y);
    const midX = (p1.x + p2.x) / 2;
    const midY = (p1.y + p2.y) / 2;
    if (lastPinchDist > 0) zoomAt(midX, midY, dist / lastPinchDist);
    lastPinchDist = dist;
  }
}

function endPointer(e) {
  pointers.delete(e.pointerId);
  if (pointers.size < 2) lastPinchDist = 0;
  if (!pointers.size) isPanning.value = false;
}

function onWheel(e) {
  e.preventDefault();
  const factor = Math.exp(-e.deltaY * 0.0015);
  zoomAt(e.clientX, e.clientY, factor);
}

let resizeObs = null;
let lastFitKey = "";
onMounted(() => {
  const doFit = () => {
    const pr = viewportRef.value?.getBoundingClientRect();
    if (!pr || !layout.value.W) return;
    const key = `${Math.round(pr.width)}x${Math.round(pr.height)}#${layout.value.nodes.length}`;
    if (key === lastFitKey) return;
    lastFitKey = key;
    fitView();
  };
  if (viewportRef.value && typeof ResizeObserver !== "undefined") {
    resizeObs = new ResizeObserver(doFit);
    resizeObs.observe(viewportRef.value);
  }
  nextTick(doFit);
});
onBeforeUnmount(() => { resizeObs?.disconnect(); resizeObs = null; });
watch(() => layout.value.nodes.length, () => { lastFitKey = ""; nextTick(fitView); });
</script>

<template>
  <div class="w-full min-w-0">
    <div
      ref="viewportRef"
      class="relative h-[320px] w-full min-w-0 overflow-hidden rounded-[14px] border border-border-subtle bg-bg shadow-[inset_0_1px_3px_rgba(0,0,0,0.25)] sm:h-[480px]"
      :class="isPanning ? 'cursor-grabbing' : 'cursor-grab'"
    >
      <div v-if="!effectiveProviders.length" class="flex h-full items-center justify-center text-text-muted text-sm">
        No providers connected
      </div>
      <svg
        v-else
        ref="svgRef"
        class="block h-full w-full touch-none select-none"
        role="img"
        aria-label="Provider topology"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="endPointer"
        @pointercancel="endPointer"
        @wheel="onWheel"
      >
        <defs>
          <linearGradient
            v-for="n in layout.nodes.filter((x) => x.active)"
            :id="`topology-gradient-${n.id}`"
            gradientUnits="userSpaceOnUse"
            :x1="layout.CX"
            :y1="layout.CY"
            :x2="n.x"
            :y2="n.y"
          >
            <stop offset="0%" stop-color="var(--color-primary)" />
            <stop offset="55%" stop-color="#fbbf24" />
            <stop offset="100%" stop-color="#22d3ee" />
          </linearGradient>
        </defs>

        <g :transform="`translate(${view.tx} ${view.ty}) scale(${view.scale})`">
        <template v-for="n in layout.nodes" :key="n.id">
          <g v-if="n.active" class="topology-edge-electric">
            <path :d="n.path" fill="none" :stroke="`url(#topology-gradient-${n.id})`" stroke-width="11" stroke-opacity="0.38" stroke-linecap="round" class="topology-edge-halo" />
            <path :d="n.path" fill="none" :stroke="`url(#topology-gradient-${n.id})`" stroke-width="5" stroke-opacity="0.9" stroke-linecap="round" class="topology-edge-plasma" />
            <path :d="n.path" fill="none" stroke="#f8fafc" stroke-width="2.4" class="topology-edge-kame" />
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
        <foreignObject :x="layout.CX - ROUTER_W / 2" :y="layout.CY - ROUTER_H / 2" :width="ROUTER_W" :height="ROUTER_H">
          <div
            :class="[
              'flex h-full items-center justify-center rounded-[16px] border px-2',
              layout.powering
                ? 'topology-router-core border-primary bg-gradient-to-br from-primary/25 via-amber-400/20 to-cyan-400/25'
                : 'border-border bg-surface',
            ]"
            :style="{ boxShadow: '0 6px 18px rgba(0,0,0,0.35), 0 1px 3px rgba(0,0,0,0.4)' }"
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
              boxShadow: n.active
                ? `0 0 0 3px ${n.color}18, 0 0 22px ${n.color}38, 0 6px 18px rgba(0,0,0,0.35), 0 1px 3px rgba(0,0,0,0.4)`
                : '0 6px 18px rgba(0,0,0,0.35), 0 1px 3px rgba(0,0,0,0.4)',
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

        <!-- ponytail: partikel listrik di atas node agar tidak terpotong kotak transparan;
             path dipotong manual di tepi node router/provider (120x45 / 170x44). Upgrade: clipPath bila path berubah. -->
        <template v-for="n in layout.nodes" :key="`${n.id}-fx`">
          <g v-if="n.active" class="topology-edge-electric" pointer-events="none">
            <circle
              v-for="i in KAME_PARTICLE_COUNT"
              :key="`${n.id}-p-${i}`"
              :r="i % 2 === 0 ? 4 : 2.5"
              :fill="(i - 1) % 3 === 0 ? '#fde047' : (i - 1) % 3 === 1 ? '#67e8f9' : '#fff'"
              opacity="0.95"
              style="filter: drop-shadow(0 0 4px #22d3ee)"
            >
              <animateMotion :dur="`${0.4 + (i - 1) * 0.08}s`" repeatCount="indefinite" :path="n.clippedPath" :begin="`${(i - 1) * 0.09}s`" />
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
              <animateMotion :dur="`${0.28 + (i - 1) * 0.05}s`" repeatCount="indefinite" :path="n.clippedPath" :begin="`${(i - 1) * 0.11}s`" />
            </circle>
          </g>
        </template>
        </g>
      </svg>

      <!-- React Flow Controls asal (showInteractive=false): zoom in, zoom out, fit view -->
      <div
        v-if="effectiveProviders.length"
        class="react-flow-controls-custom absolute bottom-3 left-3 flex flex-col"
        role="group"
        aria-label="Topology controls"
      >
        <button type="button" class="flex h-7 w-7 items-center justify-center" aria-label="Zoom in" title="Zoom in" @click="zoomBy(1.2)">
          <span class="material-symbols-outlined text-[16px]">add</span>
        </button>
        <button type="button" class="flex h-7 w-7 items-center justify-center" aria-label="Zoom out" title="Zoom out" @click="zoomBy(1 / 1.2)">
          <span class="material-symbols-outlined text-[16px]">remove</span>
        </button>
        <button type="button" class="flex h-7 w-7 items-center justify-center" aria-label="Fit view" title="Fit view" @click="fitView">
          <span class="material-symbols-outlined text-[16px]">center_focus_strong</span>
        </button>
      </div>
    </div>
    <div class="mt-2 flex flex-wrap items-center gap-3 px-1 text-[11px] text-text-muted">
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-gradient-to-r from-primary to-cyan-400" />Active</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-amber-500" />Last</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-red-500" />Error</span>
      <span class="inline-flex items-center gap-1.5"><span class="h-1.5 w-4 rounded-full bg-gradient-to-r from-amber-500 to-cyan-400" />Provider</span>
    </div>
  </div>
</template>
