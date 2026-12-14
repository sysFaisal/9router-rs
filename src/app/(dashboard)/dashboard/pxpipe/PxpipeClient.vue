<!-- ponytail: port 1:1 dari 9router pxpipe/PxpipeClient.js. Data nyata dari GET /api/pxpipe/{status,health,stats,logs}; gagal request pertahankan keadaan awal "—" tanpa data palsu. Grafik SVG sepadan recharts asal, tanpa library chart baru. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";

const fmtTokens = (n) => {
  if (n >= 1000000) return `${(n / 1000000).toFixed(2)}M`;
  if (n >= 1000) return `${(n / 1000).toFixed(1)}K`;
  return String(n || 0);
};

const fmtUptime = (ms) => {
  if (!ms || ms <= 0) return "—";
  const m = Math.floor(ms / 60000);
  const h = Math.floor(m / 60);
  return h > 0 ? `${h}h${String(m % 60).padStart(2, "0")}m` : `${m}m`;
};

const fmtTime = (ts) => new Date(ts).toLocaleString();

const WINDOW_TABS = [
  { id: "today", label: "Today" },
  { id: "yesterday", label: "Yesterday" },
  { id: "last7d", label: "7 days" },
  { id: "last30d", label: "30 days" },
  { id: "all", label: "All time" },
];

const REASON_LABELS = {
  applied: "Prompt exceeded threshold",
  below_threshold: "Below size threshold",
  not_profitable: "Compression not profitable",
  below_min_chars: "Below minimum chars",
  below_min_tokens: "Below minimum tokens",
  unsupported_model: "Model not in allowlist",
  unsupported_format: "Non-Claude request format",
  timeout: "Compression timed out",
  transform_error: "Transform error",
  passthrough: "Passthrough",
  disabled: "Disabled",
  not_installed: "Not installed",
};

const status = ref(null);
const health = ref(null);
const stats = ref(null);
const logs = ref(null);
const loading = ref(false);

async function getJson(url) {
  const res = await fetch(url, { credentials: "same-origin" });
  if (!res.ok) throw new Error(`${url} ${res.status}`);
  return res.json();
}

async function load() {
  loading.value = true;
  try {
    const [s, h, st, l] = await Promise.allSettled([
      getJson("/api/pxpipe/status"),
      getJson("/api/pxpipe/health"),
      getJson("/api/pxpipe/stats"),
      getJson("/api/pxpipe/logs"),
    ]);
    if (s.status === "fulfilled") status.value = s.value;
    if (h.status === "fulfilled") health.value = h.value;
    if (st.status === "fulfilled") stats.value = st.value;
    if (l.status === "fulfilled") logs.value = l.value;
  } finally {
    loading.value = false;
  }
}
onMounted(load);

const windowId = ref("last7d");

const w = computed(() => stats.value?.windows?.[windowId.value]);
const statusLabel = computed(() =>
  !status.value
    ? "—"
    : !status.value.installed
      ? "Not installed"
      : health.value?.healthy
        ? "Healthy"
        : status.value.running
          ? "Running"
          : "Stopped",
);
const statusTone = computed(() =>
  health.value?.healthy ? "text-success" : status.value?.installed ? "text-warning" : "text-text-muted",
);

// Grafik SVG sepadan recharts asal (branch hanya tampil bila timeline punya tabungan > 0).
const chartData = computed(() => stats.value?.timeline ?? []);
const hasSavings = computed(() => chartData.value.some((d) => d.tokensSavedEst > 0));

const W = 720;
const H = 220;
const PAD_L = 48;
const PAD_R = 8;
const PAD_T = 4;
const PAD_B = 24;

const maxValue = computed(() => Math.max(1, ...chartData.value.map((d) => d.tokensSavedEst || 0)));

function xAt(i) {
  const n = chartData.value.length;
  if (n <= 1) return PAD_L;
  return PAD_L + (i * (W - PAD_L - PAD_R)) / (n - 1);
}
function yAt(v) {
  return PAD_T + (1 - (v || 0) / maxValue.value) * (H - PAD_T - PAD_B);
}

const linePath = computed(() => {
  const pts = chartData.value.map((d, i) => `${xAt(i).toFixed(1)},${yAt(d.tokensSavedEst).toFixed(1)}`);
  return pts.length ? `M${pts.join(" L")}` : "";
});
const areaPath = computed(() =>
  linePath.value
    ? `${linePath.value} L${xAt(chartData.value.length - 1).toFixed(1)},${H - PAD_B} L${PAD_L},${H - PAD_B} Z`
    : "",
);

const yTicks = computed(() =>
  [0, 0.25, 0.5, 0.75, 1].map((f) => ({
    y: PAD_T + (1 - f) * (H - PAD_T - PAD_B),
    label: fmtTokens(maxValue.value * f),
  })),
);

const xLabels = computed(() =>
  chartData.value
    .map((d, i) => ({ i, x: xAt(i), label: d.date ? String(d.date).slice(5) : "" }))
    .filter((_, i) => i % 2 === 0 || i === chartData.value.length - 1),
);

const hoverIndex = ref(-1);

const previewRecent = computed(() => (stats.value?.recent || []).slice(0, 50));

function statusBadgeClass(ev) {
  return ev.applied
    ? "bg-success/15 text-success"
    : ev.reason === "transform_error" || ev.reason === "timeout"
      ? "bg-danger/15 text-danger"
      : "bg-warning/15 text-warning";
}
</script>

<template>
  <div class="space-y-6 p-6">
    <div class="flex items-center justify-between flex-wrap gap-3">
      <h2 class="text-lg font-semibold flex items-center gap-2">
        <span class="material-symbols-outlined text-primary">image</span>
        PXPIPE Dashboard
      </h2>
      <div class="flex items-center gap-2">
        <a href="/dashboard/token-saver" class="text-xs text-primary underline hover:opacity-80">
          Token Saver settings
        </a>
        <Button size="sm" variant="ghost" :disabled="loading" @click="load">
          {{ loading ? "Refreshing…" : "Refresh" }}
        </Button>
      </div>
    </div>

    <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3">
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Status</p>
        <p class="text-xl font-semibold mt-1" :class="statusTone">{{ statusLabel }}</p>
        <p class="text-xs text-text-muted mt-0.5">
          {{ status?.enabled ? "Enabled in pipeline" : "Disabled in pipeline" }}
        </p>
      </Card>
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Version</p>
        <p class="text-xl font-semibold mt-1">{{ status?.version ? `v${status.version}` : "—" }}</p>
        <p class="text-xs text-text-muted mt-0.5">pxpipe-proxy</p>
      </Card>
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Uptime</p>
        <p class="text-xl font-semibold mt-1">{{ fmtUptime(status?.uptimeMs) }}</p>
        <p class="text-xs text-text-muted mt-0.5">module loaded</p>
      </Card>
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Requests</p>
        <p class="text-xl font-semibold mt-1">{{ w ? w.requests.toLocaleString() : "—" }}</p>
      </Card>
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Compressed</p>
        <p class="text-xl font-semibold mt-1 text-success">{{ w ? w.compressed.toLocaleString() : "—" }}</p>
      </Card>
      <Card padding="sm">
        <p class="text-xs text-text-muted uppercase tracking-wide">Bypassed</p>
        <p class="text-xl font-semibold mt-1">{{ w ? w.bypassed.toLocaleString() : "—" }}</p>
      </Card>
    </div>

    <Card padding="sm">
      <div class="flex items-center justify-between flex-wrap gap-3 mb-4">
        <h3 class="font-medium">Token savings (estimated)</h3>
        <div class="flex items-center gap-1 rounded-full lg-inset p-1">
          <button
            v-for="tab in WINDOW_TABS"
            :key="tab.id"
            type="button"
            :aria-pressed="windowId === tab.id"
            class="px-3 py-1 rounded-full text-xs font-medium transition-colors"
            :class="
              windowId === tab.id
                ? 'bg-[#e56a4a] text-white shadow-sm'
                : 'text-text-muted hover:text-text-main hover:bg-surface-2'
            "
            @click="windowId = tab.id"
          >
            {{ tab.label }}
          </button>
        </div>
      </div>
      <div class="grid grid-cols-2 md:grid-cols-4 gap-4 text-center">
        <div>
          <p class="text-xs text-text-muted">Original tokens</p>
          <p class="text-lg font-semibold">{{ w ? fmtTokens(w.tokensBeforeEst) : "—" }}</p>
        </div>
        <div>
          <p class="text-xs text-text-muted">After PXPIPE</p>
          <p class="text-lg font-semibold">{{ w ? fmtTokens(w.tokensAfterEst) : "—" }}</p>
        </div>
        <div>
          <p class="text-xs text-text-muted">Saved</p>
          <p class="text-lg font-semibold text-success">{{ w ? fmtTokens(w.tokensSavedEst) : "—" }}</p>
        </div>
        <div>
          <p class="text-xs text-text-muted">Reduction</p>
          <p class="text-lg font-semibold text-success">{{ w ? `${w.savedPct}%` : "—" }}</p>
        </div>
      </div>
      <p class="text-xs text-text-muted mt-3">
        Estimates from body size before/after imaging; billed usage per request (recorded on the Usage page) remains
        the ground truth. Images generated:
        {{ w ? w.imagesGenerated.toLocaleString() : "—" }} · avg compression time:
        {{ w ? `${w.avgCompressionMs}ms` : "—" }} · errors: {{ w ? w.errors : "—" }}
      </p>
    </Card>

    <Card padding="sm">
      <h3 class="font-medium mb-3">Tokens saved — last 30 days</h3>
      <div v-if="hasSavings" class="relative">
        <svg
          :viewBox="`0 0 ${W} ${H}`"
          class="block h-[220px] w-full text-text-muted"
          role="img"
          aria-label="Tokens saved chart"
          @mouseleave="hoverIndex = -1"
        >
          <defs>
            <linearGradient id="gradPxpipe" x1="0" y1="0" x2="0" y2="1">
              <stop offset="5%" stop-color="var(--color-success)" stop-opacity="0.25" />
              <stop offset="95%" stop-color="var(--color-success)" stop-opacity="0" />
            </linearGradient>
          </defs>
          <g v-for="(t, ti) in yTicks" :key="ti">
            <line
              :x1="PAD_L"
              :x2="W - PAD_R"
              :y1="t.y"
              :y2="t.y"
              stroke="var(--color-border)"
              stroke-dasharray="3 3"
              stroke-opacity="0.6"
            />
            <text :x="PAD_L - 8" :y="t.y + 3" text-anchor="end" font-size="11" fill="currentColor" fill-opacity="0.6">
              {{ t.label }}
            </text>
          </g>
          <path :d="areaPath" fill="url(#gradPxpipe)" stroke="none" />
          <path :d="linePath" fill="none" stroke="var(--color-success)" stroke-width="2" />
          <template v-for="(d, i) in chartData" :key="i">
            <circle
              v-if="hoverIndex >= 0"
              :cx="xAt(hoverIndex)"
              :cy="yAt(chartData[hoverIndex]?.tokensSavedEst)"
              r="4"
              fill="var(--color-success)"
              stroke="#fff"
              stroke-width="1.5"
            />
            <rect
              :x="xAt(i) - 10"
              :y="PAD_T"
              :width="20"
              :height="H - PAD_T - PAD_B"
              fill="transparent"
              @mouseenter="hoverIndex = i"
            />
          </template>
          <text
            v-for="xl in xLabels"
            :key="xl.i"
            :x="xl.x"
            :y="H - 6"
            text-anchor="middle"
            font-size="11"
            fill="currentColor"
            fill-opacity="0.6"
          >
            {{ xl.label }}
          </text>
        </svg>
        <div
          v-if="hoverIndex >= 0 && chartData[hoverIndex]"
          class="pointer-events-none absolute top-1 z-10 rounded-xl border px-2.5 py-1.5 text-xs shadow-lg"
          :style="{
            left: `${Math.min(88, Math.max(2, (xAt(hoverIndex) / W) * 100 - 6))}%`,
            backgroundColor: 'var(--color-surface)',
            borderColor: 'var(--color-border)',
            borderRadius: '12px',
            boxShadow: 'var(--lg-shadow)',
            fontSize: '12px',
            color: 'var(--color-text-main)',
          }"
        >
          <span class="font-medium">{{ chartData[hoverIndex].date }}</span>
          <span class="text-text-muted"> · Tokens saved: </span>
          <span class="tabular-nums font-semibold">{{ fmtTokens(chartData[hoverIndex].tokensSavedEst) }}</span>
        </div>
      </div>
      <div v-else class="h-32 flex items-center justify-center text-text-muted text-sm">
        No savings recorded yet — enable PXPIPE in the Token Saver and route a large Claude-format request.
      </div>
    </Card>

    <Card padding="sm">
      <h3 class="font-medium mb-3">History</h3>
      <div class="overflow-x-auto">
        <table class="w-full text-sm">
          <thead>
            <tr class="text-left text-xs text-text-muted border-b border-border">
              <th class="py-2 pr-3">Time</th>
              <th class="py-2 pr-3">Model</th>
              <th class="py-2 pr-3 text-right">Original</th>
              <th class="py-2 pr-3 text-right">Compressed</th>
              <th class="py-2 pr-3 text-right">Saved</th>
              <th class="py-2 pr-3 text-right">%</th>
              <th class="py-2 pr-3 text-right">Duration</th>
              <th class="py-2">Status</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(ev, i) in previewRecent" :key="`${ev.ts}-${i}`" class="border-b border-border/50">
              <td class="py-1.5 pr-3 whitespace-nowrap text-text-muted">{{ fmtTime(ev.ts) }}</td>
              <td class="py-1.5 pr-3 font-mono text-xs">
                {{ ev.provider ? `${ev.provider}/${ev.model}` : ev.model || "—" }}
              </td>
              <td class="py-1.5 pr-3 text-right font-mono text-xs">
                {{ ev.applied ? fmtTokens(ev.tokensBeforeEst) : "—" }}
              </td>
              <td class="py-1.5 pr-3 text-right font-mono text-xs">
                {{ ev.applied ? fmtTokens(ev.tokensAfterEst) : "—" }}
              </td>
              <td class="py-1.5 pr-3 text-right font-mono text-xs text-success">
                {{ ev.applied ? fmtTokens(ev.tokensSavedEst) : "—" }}
              </td>
              <td class="py-1.5 pr-3 text-right font-mono text-xs">{{ ev.applied ? `${ev.savedPct}%` : "—" }}</td>
              <td class="py-1.5 pr-3 text-right font-mono text-xs">
                {{ ev.durationMs != null ? `${ev.durationMs}ms` : "—" }}
              </td>
              <td class="py-1.5">
                <span class="text-xs px-2 py-0.5 rounded" :class="statusBadgeClass(ev)" :title="ev.detail || ''">
                  {{ ev.applied ? "Compressed" : REASON_LABELS[ev.reason] || ev.reason }}
                </span>
              </td>
            </tr>
            <tr v-if="previewRecent.length === 0">
              <td colspan="8" class="py-6 text-center text-text-muted text-sm">No PXPIPE activity yet</td>
            </tr>
          </tbody>
        </table>
      </div>
    </Card>

    <Card id="logs" padding="sm">
      <h3 class="font-medium mb-3">PXPIPE Logs</h3>
      <pre
        v-if="logs?.installLog"
        class="rounded bg-black/5 dark:bg-white/5 p-3 text-xs font-mono overflow-x-auto max-h-64 overflow-y-auto whitespace-pre-wrap"
      >{{ logs.installLog }}</pre>
      <p v-else class="text-sm text-text-muted">No install log yet.</p>
    </Card>
  </div>
</template>
