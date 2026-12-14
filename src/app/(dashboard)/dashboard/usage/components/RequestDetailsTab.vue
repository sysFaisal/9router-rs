<!-- ponytail: port visual 1:1 dari 9router usage/components/RequestDetailsTab.js. Providers/details kini dari GET /api/usage/providers + GET /api/usage/request-details nyata (pola usage.rs Leptos: server pagination bila pagination terbaca, filter lokal di atas halaman server); gagal -> preview lokal. Pagination shared belum terport -> struktur setara dirender lokal di file ini (ponytail penunjuk shared asal). -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Drawer from "@/shared/components/Drawer.vue";
import { cn } from "@/shared/utils/cn.js";
import { getInputTokens, getOutputTokens, getCachedTokens, getCacheCreationTokens } from "./tokenDisplay.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  { id: "claude", name: "Claude" },
  { id: "codex", name: "Codex" },
  { id: "gemini", name: "Gemini" },
  { id: "kiro", name: "Kiro" },
];

const previewProviderNames = {
  claude: "Claude",
  codex: "Codex",
  gemini: "Gemini",
  kiro: "Kiro",
};

const previewDetails = [
  {
    id: "preview-req-001",
    timestamp: "2026-12-14T10:24:31.000Z",
    model: "claude-sonnet-4-5",
    provider: "claude",
    status: "success",
    tokens: { prompt_tokens: 18432, completion_tokens: 2048, cached_tokens: 9216, cache_creation_input_tokens: 1024 },
    latency: { ttft: 412, total: 2860 },
    request: { model: "claude-sonnet-4-5", messages: [{ role: "user", content: "Preview request body (static slice)." }] },
    providerRequest: { model: "claude-sonnet-4-5", messages: [{ role: "user", content: "Preview request body (static slice)." }] },
    providerResponse: { id: "preview-resp-001", model: "claude-sonnet-4-5", content: [{ type: "text", text: "Preview provider response." }] },
    response: { content: "Preview provider response.", thinking: "Preview thinking process for the static slice." },
  },
  {
    id: "preview-req-002",
    timestamp: "2026-12-14T10:21:07.000Z",
    model: "gpt-5-codex",
    provider: "codex",
    status: "success",
    tokens: { input_tokens: 9120, output_tokens: 1344, cached_tokens: 4096 },
    latency: { ttft: 288, total: 1915 },
    request: { model: "gpt-5-codex", input: "Preview request body (static slice)." },
    providerRequest: null,
    providerResponse: null,
    response: { content: "Preview response content." },
  },
  {
    id: "preview-req-003",
    timestamp: "2026-12-14T10:18:44.000Z",
    model: "gemini-2.5-pro",
    provider: "gemini",
    status: "error",
    tokens: { prompt_tokens: 5120, completion_tokens: 0 },
    latency: { ttft: 0, total: 1240 },
    pxpipe: { applied: false, reason: "no_image", detail: "No images in request" },
    request: { model: "gemini-2.5-pro", contents: [{ role: "user", parts: [{ text: "Preview request body (static slice)." }] }] },
    providerRequest: null,
    providerResponse: null,
    response: { content: "[No content]" },
  },
  {
    id: "preview-req-004",
    timestamp: "2026-12-14T10:15:02.000Z",
    model: "claude-sonnet-4-5",
    provider: "claude",
    status: "success",
    tokens: { prompt_tokens: 24576, completion_tokens: 3102, cached_tokens: 12288, cache_creation_input_tokens: 2048 },
    latency: { ttft: 505, total: 3420 },
    pxpipe: { applied: true, tokensBeforeEst: 24576, tokensAfterEst: 16896, savedPct: 31, imageCount: 2, durationMs: 84 },
    request: { model: "claude-sonnet-4-5", messages: [{ role: "user", content: "Preview request with image (static slice)." }] },
    providerRequest: { model: "claude-sonnet-4-5", messages: [{ role: "user", content: "Preview request with image (static slice)." }] },
    providerResponse: { id: "preview-resp-004", model: "claude-sonnet-4-5" },
    response: { content: "Preview response content." },
  },
];

const providers = ref([...previewProviders]);
const providerNameCache = ref({ ...previewProviderNames });
const details = ref([...previewDetails]);
const serverTotal = ref(-1);
const serverTotalPages = ref(-1);
const detailsSeq = ref(0);

const page = ref(1);
const pageSize = ref(20);
const selectedDetail = ref(null);
const isDrawerOpen = ref(false);
const filters = ref({ provider: "", startDate: "", endDate: "" });

function getProviderName(providerId) {
  if (!providerId) return providerId;
  return providerNameCache.value[providerId] || providerId;
}

const filteredDetails = computed(() => {
  let list = details.value;
  if (filters.value.provider) list = list.filter((d) => d.provider === filters.value.provider);
  if (filters.value.startDate) list = list.filter((d) => new Date(d.timestamp) >= new Date(filters.value.startDate));
  if (filters.value.endDate) list = list.filter((d) => new Date(d.timestamp) <= new Date(filters.value.endDate));
  return list;
});

const totalItems = computed(() => (serverTotal.value >= 0 ? serverTotal.value : filteredDetails.value.length));
const totalPages = computed(() => (serverTotalPages.value >= 1 ? serverTotalPages.value : Math.max(1, Math.ceil(totalItems.value / pageSize.value))));
const pagedDetails = computed(() => {
  if (serverTotal.value >= 0) return filteredDetails.value;
  const start = (page.value - 1) * pageSize.value;
  return filteredDetails.value.slice(start, start + pageSize.value);
});

function handleViewDetail(detail) {
  selectedDetail.value = detail;
  isDrawerOpen.value = true;
}

async function fetchDetailsPage() {
  const seq = ++detailsSeq.value;
  try {
    const res = await fetch(`/api/usage/request-details?page=${page.value}&pageSize=${pageSize.value}`, { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (seq !== detailsSeq.value) return;
    if (v && Array.isArray(v.details)) details.value = v.details;
    const pg = v && v.pagination && typeof v.pagination === "object" ? v.pagination : null;
    if (pg && typeof pg.totalItems === "number" && typeof pg.totalPages === "number") {
      serverTotal.value = pg.totalItems;
      serverTotalPages.value = Math.max(1, pg.totalPages);
    }
  } catch {
    // ponytail: gagal fetch pertahankan data terakhir/preview.
  }
}

async function fetchProvidersList() {
  try {
    const res = await fetch("/api/usage/providers", { credentials: "same-origin" });
    if (!res.ok) return;
    const v = await res.json();
    if (!Array.isArray(v)) return;
    const list = v
      .map((item) => {
        if (typeof item === "string") return { id: item, name: item };
        if (item && typeof item === "object" && typeof item.id === "string") return { id: item.id, name: typeof item.name === "string" && item.name ? item.name : item.id };
        return null;
      })
      .filter(Boolean);
    if (list.length) {
      providers.value = list;
      providerNameCache.value = Object.fromEntries(list.map((p) => [p.id, p.name]));
    }
  } catch {
    // ponytail: gagal fetch pertahankan preview lokal.
  }
}

function handlePageChange(newPage) {
  page.value = Math.min(Math.max(1, newPage), totalPages.value);
  if (serverTotal.value >= 0) fetchDetailsPage();
}

function handlePageSizeChange(newPageSize) {
  pageSize.value = newPageSize;
  page.value = 1;
  if (serverTotal.value >= 0) fetchDetailsPage();
}

onMounted(async () => {
  await fetchProvidersList();
  await fetchDetailsPage();
});

function handleClearFilters() {
  filters.value = { provider: "", startDate: "", endDate: "" };
}

const hasFilters = computed(() => Boolean(filters.value.provider || filters.value.startDate || filters.value.endDate));

// CollapsibleSection asal (komponen lokal di file asal) — state per section.
const openSections = ref({ clientRequest: true, providerRequest: false, providerResponse: false, clientResponse: true });
function toggleSection(key) {
  openSections.value = { ...openSections.value, [key]: !openSections.value[key] };
}
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6">
    <Card padding="md">
      <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <div class="flex min-w-0 flex-col gap-2">
          <label for="provider-filter" class="text-sm font-medium text-text-main">Provider</label>
          <select
            id="provider-filter"
            v-model="filters.provider"
            :class="cn('h-9 px-3 rounded-full lg-inset', 'text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30', 'w-full min-w-0 cursor-pointer')"
            @change="page = 1"
          >
            <option value="">All Providers</option>
            <option v-for="provider in providers" :key="provider.id" :value="provider.id">{{ provider.name }}</option>
          </select>
        </div>

        <div class="flex min-w-0 flex-col gap-2">
          <label for="start-date-filter" class="text-sm font-medium text-text-main">Start Date</label>
          <input
            id="start-date-filter"
            v-model="filters.startDate"
            type="datetime-local"
            :class="cn('h-9 px-3 rounded-full lg-inset', 'w-full min-w-0 text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30')"
            @change="page = 1"
          />
        </div>

        <div class="flex min-w-0 flex-col gap-2">
          <label for="end-date-filter" class="text-sm font-medium text-text-main">End Date</label>
          <input
            id="end-date-filter"
            v-model="filters.endDate"
            type="datetime-local"
            :class="cn('h-9 px-3 rounded-full lg-inset', 'w-full min-w-0 text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/30')"
            @change="page = 1"
          />
        </div>

        <div class="flex min-w-0 flex-col gap-2 sm:col-span-2 lg:col-span-1">
          <span class="hidden text-sm font-medium text-text-main opacity-0 lg:block" aria-hidden="true">Clear</span>
          <Button
            variant="ghost"
            :disabled="!hasFilters"
            class-name="w-full"
            @click="handleClearFilters"
          >
            Clear Filters
          </Button>
        </div>
      </div>
    </Card>

    <Card padding="none">
      <div class="overflow-x-auto">
        <table class="w-full min-w-[880px]">
          <thead>
            <tr class="border-b border-black/5 dark:border-white/5">
              <th class="p-4 text-left text-sm font-semibold text-text-main">Timestamp</th>
              <th class="p-4 text-left text-sm font-semibold text-text-main">Model</th>
              <th class="p-4 text-left text-sm font-semibold text-text-main">Provider</th>
              <th class="p-4 text-right text-sm font-semibold text-text-main">Input Tokens</th>
              <th class="p-4 text-right text-sm font-semibold text-text-main">Cached</th>
              <th class="p-4 text-right text-sm font-semibold text-text-main">Cache Creation</th>
              <th class="p-4 text-right text-sm font-semibold text-text-main">Output Tokens</th>
              <th class="p-4 text-left text-sm font-semibold text-text-main">Latency</th>
              <th class="p-4 text-center text-sm font-semibold text-text-main">Action</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="pagedDetails.length === 0">
              <td colspan="9" class="p-8 text-center text-text-muted">No request details found</td>
            </tr>
            <tr
              v-for="(detail, index) in pagedDetails"
              v-else
              :key="`${detail.id}-${index}`"
              class="border-b border-black/5 transition-colors last:border-b-0 hover:bg-black/[0.02] dark:border-white/5 dark:hover:bg-white/[0.02]"
            >
              <td class="whitespace-nowrap p-4 text-sm text-text-main">{{ new Date(detail.timestamp).toLocaleString() }}</td>
              <td class="max-w-[260px] truncate p-4 font-mono text-sm text-text-main">{{ detail.model }}</td>
              <td class="max-w-[180px] truncate p-4 text-sm text-text-main">
                <span class="font-medium">{{ getProviderName(detail.provider) }}</span>
              </td>
              <td class="p-4 text-right font-mono text-sm text-text-main">{{ getInputTokens(detail.tokens).toLocaleString() }}</td>
              <td class="p-4 text-right font-mono text-sm text-text-main">{{ getCachedTokens(detail.tokens) > 0 ? getCachedTokens(detail.tokens).toLocaleString() : "—" }}</td>
              <td class="p-4 text-right font-mono text-sm text-text-main">{{ getCacheCreationTokens(detail.tokens) > 0 ? getCacheCreationTokens(detail.tokens).toLocaleString() : "—" }}</td>
              <td class="p-4 text-right font-mono text-sm text-text-main">{{ getOutputTokens(detail.tokens).toLocaleString() }}</td>
              <td class="p-4 text-sm text-text-muted">
                <div class="flex flex-col gap-0.5">
                  <div>TTFT: <span class="font-mono">{{ detail.latency?.ttft || 0 }}ms</span></div>
                  <div>Total: <span class="font-mono">{{ detail.latency?.total || 0 }}ms</span></div>
                </div>
              </td>
              <td class="p-4 text-center">
                <Button variant="outline" size="sm" @click="handleViewDetail(detail)">Detail</Button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <!-- ponytail: shared Pagination belum terport — struktur setara lokal (prev/next + page size) mengikuti Pagination asal. -->
      <div v-if="pagedDetails.length > 0" class="border-t border-black/5 dark:border-white/5">
        <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
          <span class="text-xs text-text-muted">
            Showing {{ totalItems === 0 ? 0 : (page - 1) * pageSize + 1 }}-{{ Math.min(page * pageSize, totalItems) }} of {{ totalItems }}
          </span>
          <div class="flex items-center gap-2">
            <select
              :value="pageSize"
              class="h-8 cursor-pointer rounded-full px-2 text-xs text-text-main lg-inset outline-none"
              aria-label="Items per page"
              @change="handlePageSizeChange(Number($event.target.value))"
            >
              <option :value="10">10 / page</option>
              <option :value="20">20 / page</option>
              <option :value="50">50 / page</option>
              <option :value="100">100 / page</option>
            </select>
            <Button size="sm" variant="outline" :disabled="page <= 1" @click="handlePageChange(page - 1)">Prev</Button>
            <span class="text-xs text-text-muted">Page {{ page }} / {{ totalPages }}</span>
            <Button size="sm" variant="outline" :disabled="page >= totalPages" @click="handlePageChange(page + 1)">Next</Button>
          </div>
        </div>
      </div>
    </Card>

    <Drawer :is-open="isDrawerOpen" title="Request Details" width="lg" @close="isDrawerOpen = false">
      <div v-if="selectedDetail" class="space-y-6">
        <div class="grid min-w-0 grid-cols-1 gap-4 text-sm sm:grid-cols-2">
          <div>
            <span class="text-text-muted">ID:</span>{" "}
            <span class="break-all font-mono text-text-main">{{ selectedDetail.id }}</span>
          </div>
          <div>
            <span class="text-text-muted">Timestamp:</span>{" "}
            <span class="text-text-main">{{ new Date(selectedDetail.timestamp).toLocaleString() }}</span>
          </div>
          <div>
            <span class="text-text-muted">Provider:</span>{" "}
            <span class="font-medium text-text-main">{{ getProviderName(selectedDetail.provider) }}</span>
          </div>
          <div>
            <span class="text-text-muted">Model:</span>{" "}
            <span class="font-mono text-text-main">{{ selectedDetail.model }}</span>
          </div>
          <div>
            <span class="text-text-muted">Status:</span>{" "}
            <span :class="cn('font-medium', selectedDetail.status === 'success' ? 'text-green-600' : 'text-red-600')">{{ selectedDetail.status }}</span>
          </div>
          <div>
            <span class="text-text-muted">Latency:</span>{" "}
            <span class="font-mono text-text-main">TTFT {{ selectedDetail.latency?.ttft || 0 }}ms / Total {{ selectedDetail.latency?.total || 0 }}ms</span>
          </div>
          <div>
            <span class="text-text-muted">Input Tokens:</span>{" "}
            <span class="font-mono text-text-main">{{ getInputTokens(selectedDetail.tokens).toLocaleString() }}</span>
          </div>
          <div v-if="getCachedTokens(selectedDetail.tokens) > 0">
            <span class="text-text-muted">Cached Tokens:</span>{" "}
            <span class="font-mono text-text-main">{{ getCachedTokens(selectedDetail.tokens).toLocaleString() }}</span>
          </div>
          <div v-if="getCacheCreationTokens(selectedDetail.tokens) > 0">
            <span class="text-text-muted">Cache Creation:</span>{" "}
            <span class="font-mono text-text-main">{{ getCacheCreationTokens(selectedDetail.tokens).toLocaleString() }}</span>
          </div>
          <div>
            <span class="text-text-muted">Output Tokens:</span>{" "}
            <span class="font-mono text-text-main">{{ getOutputTokens(selectedDetail.tokens).toLocaleString() }}</span>
          </div>
        </div>

        <div v-if="selectedDetail.pxpipe" class="rounded-lg border border-black/5 p-4 dark:border-white/5">
          <div class="mb-2 flex items-center gap-2">
            <span class="material-symbols-outlined text-[18px] text-text-muted">image</span>
            <span class="text-sm font-semibold text-text-main">PXPIPE</span>
            <span
              :class="cn('rounded px-2 py-0.5 text-xs', selectedDetail.pxpipe.applied ? 'bg-green-500/15 text-green-600' : 'bg-amber-500/15 text-amber-600')"
            >
              {{ selectedDetail.pxpipe.applied ? "Activated" : "Skipped" }}
            </span>
          </div>
          <div v-if="selectedDetail.pxpipe.applied" class="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
            <div>
              <span class="block text-xs text-text-muted">Original (est.)</span>
              <span class="font-mono">{{ (selectedDetail.pxpipe.tokensBeforeEst || 0).toLocaleString() }} tokens</span>
            </div>
            <div>
              <span class="block text-xs text-text-muted">Compressed (est.)</span>
              <span class="font-mono">{{ (selectedDetail.pxpipe.tokensAfterEst || 0).toLocaleString() }} tokens</span>
            </div>
            <div>
              <span class="block text-xs text-text-muted">Saved</span>
              <span class="font-mono text-green-600">{{ selectedDetail.pxpipe.savedPct || 0 }}%</span>
            </div>
            <div>
              <span class="block text-xs text-text-muted">Images</span>
              <span class="font-mono">{{ selectedDetail.pxpipe.imageCount || 0 }} ({{ selectedDetail.pxpipe.durationMs || 0 }}ms)</span>
            </div>
          </div>
          <p v-else class="text-sm text-text-muted">
            Reason: <span class="font-mono">{{ selectedDetail.pxpipe.reason }}</span>
            <template v-if="selectedDetail.pxpipe.detail"> — {{ selectedDetail.pxpipe.detail }}</template>
          </p>
        </div>

        <div class="space-y-4">
          <!-- CollapsibleSection 1: Client Request -->
          <div class="overflow-hidden rounded-lg border border-black/5 dark:border-white/5">
            <button
              type="button"
              class="flex w-full items-center justify-between bg-black/[0.02] p-3 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]"
              @click="toggleSection('clientRequest')"
            >
              <div class="flex items-center gap-2">
                <span class="material-symbols-outlined text-[18px] text-text-muted">input</span>
                <span class="text-sm font-semibold text-text-main">1. Client Request (Input)</span>
              </div>
              <span :class="cn('material-symbols-outlined text-[20px] text-text-muted transition-transform duration-200', openSections.clientRequest && 'rotate-90')">chevron_right</span>
            </button>
            <div v-if="openSections.clientRequest" class="border-t border-black/5 p-4 dark:border-white/5">
              <pre class="max-h-[300px] max-w-full overflow-auto rounded-lg border border-black/5 bg-black/5 p-3 font-mono text-xs text-text-main dark:border-white/5 dark:bg-white/5 sm:p-4">{{ JSON.stringify(selectedDetail.request, null, 2) }}</pre>
            </div>
          </div>

          <!-- CollapsibleSection 2: Provider Request -->
          <div v-if="selectedDetail.providerRequest" class="overflow-hidden rounded-lg border border-black/5 dark:border-white/5">
            <button
              type="button"
              class="flex w-full items-center justify-between bg-black/[0.02] p-3 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]"
              @click="toggleSection('providerRequest')"
            >
              <div class="flex items-center gap-2">
                <span class="material-symbols-outlined text-[18px] text-text-muted">translate</span>
                <span class="text-sm font-semibold text-text-main">2. Provider Request (Translated)</span>
              </div>
              <span :class="cn('material-symbols-outlined text-[20px] text-text-muted transition-transform duration-200', openSections.providerRequest && 'rotate-90')">chevron_right</span>
            </button>
            <div v-if="openSections.providerRequest" class="border-t border-black/5 p-4 dark:border-white/5">
              <pre class="max-h-[300px] max-w-full overflow-auto rounded-lg border border-black/5 bg-black/5 p-3 font-mono text-xs text-text-main dark:border-white/5 dark:bg-white/5 sm:p-4">{{ JSON.stringify(selectedDetail.providerRequest, null, 2) }}</pre>
            </div>
          </div>

          <!-- CollapsibleSection 3: Provider Response -->
          <div v-if="selectedDetail.providerResponse" class="overflow-hidden rounded-lg border border-black/5 dark:border-white/5">
            <button
              type="button"
              class="flex w-full items-center justify-between bg-black/[0.02] p-3 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]"
              @click="toggleSection('providerResponse')"
            >
              <div class="flex items-center gap-2">
                <span class="material-symbols-outlined text-[18px] text-text-muted">data_object</span>
                <span class="text-sm font-semibold text-text-main">3. Provider Response (Raw)</span>
              </div>
              <span :class="cn('material-symbols-outlined text-[20px] text-text-muted transition-transform duration-200', openSections.providerResponse && 'rotate-90')">chevron_right</span>
            </button>
            <div v-if="openSections.providerResponse" class="border-t border-black/5 p-4 dark:border-white/5">
              <pre class="max-h-[300px] max-w-full overflow-auto rounded-lg border border-black/5 bg-black/5 p-3 font-mono text-xs text-text-main dark:border-white/5 dark:bg-white/5 sm:p-4">{{ typeof selectedDetail.providerResponse === "object" ? JSON.stringify(selectedDetail.providerResponse, null, 2) : selectedDetail.providerResponse }}</pre>
            </div>
          </div>

          <!-- CollapsibleSection 4: Client Response -->
          <div class="overflow-hidden rounded-lg border border-black/5 dark:border-white/5">
            <button
              type="button"
              class="flex w-full items-center justify-between bg-black/[0.02] p-3 transition-colors hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04]"
              @click="toggleSection('clientResponse')"
            >
              <div class="flex items-center gap-2">
                <span class="material-symbols-outlined text-[18px] text-text-muted">output</span>
                <span class="text-sm font-semibold text-text-main">4. Client Response (Final)</span>
              </div>
              <span :class="cn('material-symbols-outlined text-[20px] text-text-muted transition-transform duration-200', openSections.clientResponse && 'rotate-90')">chevron_right</span>
            </button>
            <div v-if="openSections.clientResponse" class="border-t border-black/5 p-4 dark:border-white/5">
              <div v-if="selectedDetail.response?.thinking" class="mb-4">
                <h4 class="mb-2 flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-text-main opacity-70">
                  <span class="material-symbols-outlined text-[16px]">psychology</span>
                  Thinking Process
                </h4>
                <pre class="max-h-[200px] max-w-full overflow-auto rounded-lg border border-amber-200 bg-amber-50 p-3 font-mono text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100 sm:p-4">{{ selectedDetail.response.thinking }}</pre>
              </div>
              <h4 class="mb-2 text-xs font-semibold uppercase tracking-wide text-text-main opacity-70">Content</h4>
              <pre class="max-h-[300px] max-w-full overflow-auto rounded-lg border border-black/5 bg-black/5 p-3 font-mono text-xs text-text-main dark:border-white/5 dark:bg-white/5 sm:p-4">{{ selectedDetail.response?.content || "[No content]" }}</pre>
            </div>
          </div>
        </div>
      </div>
    </Drawer>
  </div>
</template>
