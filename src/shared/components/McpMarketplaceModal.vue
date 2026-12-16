<!-- ponytail: port 1:1 dari 9router src/shared/components/McpMarketplaceModal.js. Registry dan daftar tools asal dimuat/diprobe dari API — di slice statis tidak ada pemuatan/probe jaringan; daftar hanya dari prop `servers` (dan daftar tools hanya dari `toolNames` tiap server bila tersedia). Konfirmasi Add asal meneruskan pilihan ke callback pemakai — dipertahankan sebagai emit `add` lokal. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  addedNames: { type: Array, default: () => [] },
  servers: { type: Array, default: () => [] },
});

const emit = defineEmits(["close", "add", "update:isOpen"]);

// ponytail: registry & probe tools dimuat dari backend nyata (`/api/cli-tools/
// cowork-mcp-{registry,tools}`); prop `servers` hanya override untuk pemakai lain.
const REGISTRY_ENDPOINT = "/api/cli-tools/cowork-mcp-registry";
const TOOLS_ENDPOINT = "/api/cli-tools/cowork-mcp-tools";

const servers = ref([]);
const serversLoading = ref(false);
const serversError = ref("");
const toolsCache = ref({});
const toolsLoading = ref({});

watch(
  () => props.isOpen,
  (open) => {
    if (!open || servers.value.length) return;
    serversLoading.value = true;
    serversError.value = "";
    fetch(REGISTRY_ENDPOINT, { credentials: "same-origin" })
      .then((r) => r.json())
      .then((d) => {
        if (d?.error) serversError.value = String(d.error);
        else servers.value = Array.isArray(d?.servers) ? d.servers : [];
      })
      .catch((e) => {
        serversError.value = e?.message || "Failed to load MCP registry";
      })
      .finally(() => {
        serversLoading.value = false;
      });
  },
  { immediate: true },
);

const serverList = computed(() => (props.servers?.length ? props.servers : servers.value));

const search = ref("");
const filter = ref("all");
const expandedUrl = ref(null);
const toolSelection = ref({});

const addedSet = computed(() => new Set(props.addedNames || []));

const filtered = computed(() => {
  const q = search.value.trim().toLowerCase();
  return serverList.value.filter((s) => {
    if (filter.value === "authless" && s.oauth) return false;
    if (filter.value === "oauth" && !s.oauth) return false;
    if (!q) return true;
    return (
      (s.title || "").toLowerCase().includes(q) ||
      (s.description || "").toLowerCase().includes(q) ||
      (s.name || "").toLowerCase().includes(q)
    );
  });
});

function serverKey(s) {
  return s.slug || s.name;
}

function toolNamesFor(server) {
  return Array.isArray(server.toolNames) ? server.toolNames : [];
}

// Probe tool per server (POST) seperti asal; fallback `toolNames` registry bila kosong.
async function fetchTools(server) {
  if (toolsCache.value[server.url]) return;
  toolsLoading.value = { ...toolsLoading.value, [server.url]: true };
  try {
    const r = await fetch(TOOLS_ENDPOINT, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url: server.url }),
    });
    const d = await r.json().catch(() => ({}));
    const tools = Array.isArray(d?.tools) ? d.tools : [];
    const names = tools.length > 0 ? tools.map((t) => t.name) : toolNamesFor(server);
    toolsCache.value = { ...toolsCache.value, [server.url]: { tools, requiresAuth: !!d?.requiresAuth, error: d?.error } };
    const prev = toolSelection.value[server.url] || {};
    toolSelection.value = { ...toolSelection.value, [server.url]: Object.fromEntries(names.map((n) => [n, prev[n] !== false])) };
  } catch (e) {
    toolsCache.value = { ...toolsCache.value, [server.url]: { tools: [], error: e?.message || "Failed to probe tools" } };
  } finally {
    toolsLoading.value = { ...toolsLoading.value, [server.url]: false };
  }
}

function expandServer(server) {
  if (expandedUrl.value === server.url) {
    expandedUrl.value = null;
    return;
  }
  expandedUrl.value = server.url;
  const sel = toolSelection.value[server.url] || {};
  const next = { ...sel };
  for (const name of toolNamesFor(server)) {
    if (!(name in next)) next[name] = true;
  }
  toolSelection.value = { ...toolSelection.value, [server.url]: next };
  fetchTools(server);
}

function toggleTool(url, tool) {
  const sel = toolSelection.value[url] || {};
  toolSelection.value = { ...toolSelection.value, [url]: { ...sel, [tool]: !sel[tool] } };
}

function setAllTools(url, value) {
  const sel = toolSelection.value[url] || {};
  toolSelection.value = {
    ...toolSelection.value,
    [url]: Object.fromEntries(Object.keys(sel).map((t) => [t, value])),
  };
}

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: Konfirmasi Add asal meneruskan pilihan ke callback pemakai (tanpa jaringan langsung di file ini) — dipertahankan sebagai emit `add` lokal; pemakai slice statis tidak menyimpan apa pun.
function confirmAdd(server) {
  const sel = toolSelection.value[server.url] || {};
  const enabled = Object.keys(sel).filter((t) => sel[t]);
  emit("add", {
    name: server.slug || server.name,
    title: server.title,
    description: server.description,
    url: server.url,
    transport: server.transport,
    oauth: server.oauth,
    toolNames: enabled,
  });
  expandedUrl.value = null;
}
</script>

<template>
  <Modal :is-open="isOpen" title="Browse MCP Marketplace" size="lg" @close="onClose">
    <div class="flex flex-col gap-3">
      <div class="flex items-center gap-2">
        <input
          v-model="search"
          type="text"
          placeholder="Search by name or description..."
          class="flex-1 px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
        />
        <select
          v-model="filter"
          class="px-2 py-1.5 bg-surface rounded text-xs border border-border focus:outline-none focus:ring-1 focus:ring-primary/50"
        >
          <option value="all">All</option>
          <option value="authless">Authless</option>
          <option value="oauth">OAuth</option>
        </select>
      </div>

      <div class="flex flex-col gap-1 max-h-[60vh] overflow-y-auto">
        <p v-if="serversLoading" class="text-xs text-text-muted px-2 py-3">Loading servers…</p>
        <p v-else-if="serversError" role="alert" class="text-xs text-red-500 px-2 py-3">{{ serversError }}</p>
        <div v-else-if="filtered.length === 0" class="text-center text-xs text-text-muted py-6">No servers match filter</div>
        <div
          v-for="server in filtered"
          :key="server.url || serverKey(server)"
          class="rounded border border-transparent hover:border-border"
        >
          <div class="flex items-start gap-2 px-2 py-2 hover:bg-black/5 dark:hover:bg-white/5">
            <img
              v-if="server.iconUrl"
              :src="server.iconUrl"
              alt=""
              loading="lazy"
              decoding="async"
              class="size-7 rounded shrink-0 object-contain"
              @error="$event.target.style.display = 'none'"
            />
            <div v-else class="size-7 rounded bg-surface shrink-0" />
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-1.5 flex-wrap">
                <span class="font-medium text-xs">{{ server.title }}</span>
                <span v-if="server.oauth" class="px-1 py-0.5 text-[9px] rounded bg-amber-500/10 text-amber-600">OAuth</span>
                <span v-else class="px-1 py-0.5 text-[9px] rounded bg-green-500/10 text-green-600">Authless</span>
                <span v-if="server.toolCount > 0" class="text-[10px] text-text-muted">{{ server.toolCount }} tools</span>
              </div>
              <p v-if="server.description" class="text-[10px] text-text-muted line-clamp-2 mt-0.5">{{ server.description }}</p>
            </div>
            <button
              type="button"
              :disabled="addedSet.has(serverKey(server))"
              class="shrink-0 px-2 py-1 rounded text-[10px] font-medium transition-colors"
              :class="
                addedSet.has(serverKey(server))
                  ? 'bg-green-500/10 text-green-600 cursor-default'
                  : expandedUrl === server.url
                    ? 'bg-surface border border-border text-text-muted hover:bg-black/5'
                    : 'bg-brand-500/10 border border-brand-500/40 text-primary hover:bg-brand-500/20'
              "
              @click="addedSet.has(serverKey(server)) ? null : expandServer(server)"
            >
              {{ addedSet.has(serverKey(server)) ? "Added" : expandedUrl === server.url ? "Cancel" : "+ Add" }}
            </button>
          </div>

          <div
            v-if="expandedUrl === server.url"
            class="px-3 py-2 bg-surface/40 border-t border-border flex flex-col gap-2"
          >
            <p v-if="server.oauth" class="text-[10px] text-amber-600 bg-amber-500/10 px-2 py-1 rounded">
              🔐 OAuth required. Add now and authenticate after Apply; tool list will be discovered after first connect.
            </p>
            <p v-if="toolsLoading[server.url]" class="text-[10px] text-text-muted">Probing tools…</p>
            <p v-else-if="toolsCache[server.url]?.error" class="text-[10px] text-red-500">{{ toolsCache[server.url].error }}</p>
            <p v-if="Object.keys(toolSelection[server.url] || {}).length === 0" class="text-[10px] text-text-muted">No tools advertised by server.</p>
            <template v-else>
              <div class="flex items-center justify-between">
                <span class="text-[10px] text-text-muted">
                  {{ Object.values(toolSelection[server.url] || {}).filter(Boolean).length }}/{{ Object.keys(toolSelection[server.url] || {}).length }} tools enabled
                </span>
                <div class="flex gap-1">
                  <button type="button" class="text-[10px] text-primary hover:underline" @click="setAllTools(server.url, true)">All</button>
                  <span class="text-[10px] text-text-muted">·</span>
                  <button type="button" class="text-[10px] text-primary hover:underline" @click="setAllTools(server.url, false)">None</button>
                </div>
              </div>
              <div class="grid grid-cols-2 gap-1 max-h-40 overflow-y-auto">
                <label
                  v-for="tool in Object.keys(toolSelection[server.url] || {})"
                  :key="tool"
                  class="flex items-center gap-1.5 text-[10px] cursor-pointer hover:bg-black/5 dark:hover:bg-white/5 px-1 rounded"
                >
                  <input
                    type="checkbox"
                    :checked="!!(toolSelection[server.url] || {})[tool]"
                    class="size-3"
                    @change="toggleTool(server.url, tool)"
                  />
                  <span class="truncate">{{ tool }}</span>
                </label>
              </div>
            </template>
            <button
              type="button"
              class="self-end px-2 py-1 rounded text-[10px] font-medium bg-[#e56a4a] text-white hover:bg-[#c24a2f]"
              @click="confirmAdd(server)"
            >
              ✓ Confirm Add
            </button>
          </div>
        </div>
      </div>

      <div class="text-[10px] text-text-muted text-right">
        {{ filtered.length }} of {{ serverList.length }} servers
      </div>
    </div>
  </Modal>
</template>
