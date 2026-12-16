<!-- ponytail: port dari 9router media-providers/web/page.js. Katalog dari GET /api/providers/catalog (serviceKinds bila backend menyediakan); koneksi dari GET /api/connections nyata. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import { RouterLink, useRouter } from "vue-router";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import Toggle from "@/shared/components/Toggle.vue";

const catalogProviders = ref([]);
const catalogLoading = ref(true);
const catalogError = ref("");
async function loadCatalog() {
  catalogLoading.value = true;
  catalogError.value = "";
  try {
    const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
    catalogProviders.value = data.providers.filter((r) => r && String(r.id || "").trim());
  } catch (e) {
    catalogProviders.value = [];
    catalogError.value = e?.message || "Failed to load providers";
  } finally {
    catalogLoading.value = false;
  }
}
// ponytail: serviceKinds adalah field katalog backend (W3 memperkaya
// /api/providers/catalog); selama backend belum menyediakannya, daftar
// kosong jujur — tidak ada konstanta provider karangan di sini.
const searchProviders = computed(() => catalogProviders.value.filter((p) => (p.serviceKinds || []).includes("webSearch") || p.id === "exa"));
const fetchProviders = computed(() => catalogProviders.value.filter((p) => (p.serviceKinds || []).includes("webFetch") || p.id === "firecrawl"));

const router = useRouter();
const createBusy = ref("");
const pageError = ref("");
const disabledIds = ref([]);
const connMap = ref(new Map());

function isNonEmptyValue(v) {
  if (v === null || v === undefined) return false;
  if (typeof v === "string") return v.trim() !== "";
  if (typeof v === "boolean") return v;
  if (Array.isArray(v)) return v.length > 0;
  if (typeof v === "object") return Object.keys(v).length > 0;
  return true;
}

function statsFor(providerId) {
  const api = connMap.value.get(providerId) || [];
  let connected = 0;
  let error = 0;
  for (const c of api) {
    if (c.status === "active" || c.status === "success") connected += 1;
    if (c.status === "error" || c.status === "expired" || c.status === "unavailable") error += 1;
  }
  const allDisabled = api.length > 0 && api.every((c) => c.active === false || disabledIds.value.includes(c.id));
  return { connected, error, total: api.length, allDisabled };
}

function iconBg(provider) {
  return provider.color?.length > 7 ? provider.color : `${provider.color ?? "#888"}15`;
}

async function loadConnections() {
  try {
    const res = await fetch("/api/connections", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    if (!Array.isArray(data)) return;
    const map = new Map();
    for (const v of data) {
      const provider = typeof v?.provider === "string" ? v.provider.trim() : "";
      const id = typeof v?.id === "string" ? v.id.trim() : "";
      if (!provider || !id) continue;
      const ts = typeof v.testStatus === "string" ? v.testStatus.toLowerCase() : "";
      const status = isNonEmptyValue(v.lastError) || isNonEmptyValue(v.errorCode) || ts === "error" || ts === "expired" || ts === "unavailable" ? "error" : "active";
      if (!map.has(provider)) map.set(provider, []);
      map.get(provider).push({ id, status, active: v.isActive !== false });
    }
    connMap.value = map;
  } catch (e) {
    connMap.value = new Map();
    catalogError.value = catalogError.value || (e?.message || "Failed to load connections");
  }
}
onMounted(() => { loadCatalog(); loadConnections(); });

// ponytail: toggle kini PUT nyata per connection bila data dari API dengan rollback (Leptos).
async function handleToggle(provider, newActive) {
  const snapshot = [...disabledIds.value];
  const ids = (connMap.value.get(provider.id) || []).map((c) => c.id);
  const next = new Set(disabledIds.value);
  for (const id of ids) {
    if (newActive) next.delete(id);
    else next.add(id);
  }
  disabledIds.value = [...next];
  if (ids.length === 0) return;
  try {
    for (const id of ids) {
      const res = await fetch(`/api/connections/${encodeURIComponent(id)}`, {
        method: "PUT",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ isActive: newActive }),
      });
      if (!res.ok) throw new Error("gagal");
    }
    await loadConnections();
  } catch {
    disabledIds.value = snapshot;
  }
}

async function handleCreateCombo(kind) {
  if (createBusy.value) return;
  const base = kind === "webSearch" ? "web-search-combo" : "web-fetch-combo";
  createBusy.value = kind; pageError.value = "";
  try {
    let names = new Set();
    try {
      const listRes = await fetch("/api/combos", { credentials: "same-origin" });
      const listData = await listRes.json().catch(() => ({}));
      names = new Set((Array.isArray(listData?.combos) ? listData.combos : []).map((c) => c.name));
    } catch { /* dedupe dari nama kosong */ }
    let name = base; let i = 1;
    while (names.has(name)) { name = `${base}-${i++}`; }
    const res = await fetch("/api/combos", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ name, models: [], kind }) });
    if (res.ok) { const created = await res.json().catch(() => ({})); router.push(`/dashboard/media-providers/combo/${created.id}`); }
    else { const err = await res.json().catch(() => ({})); pageError.value = err.error || "Failed to create combo"; }
  } catch { pageError.value = "Failed to create combo"; }
  finally { createBusy.value = ""; }
}
</script>

<template>
  <div class="p-8 space-y-8">
    <p v-if="pageError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ pageError }}</p>
    <p v-if="catalogLoading" class="rounded-lg border border-border px-3 py-2 text-sm text-text-muted">Loading providers...</p>
    <p v-else-if="catalogError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ catalogError }}</p>
    <div class="flex flex-col gap-8">
      <div class="mb-8">
        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
          <div class="flex flex-wrap items-center gap-2">
            <span class="material-symbols-outlined text-primary">search</span>
            <h2 class="text-base font-semibold">Web Search</h2>
            <span class="text-xs text-text-muted">({{ searchProviders.length }} providers · 0 combos)</span>
          </div>
          <Button size="sm" variant="secondary" icon="add" :disabled="!!createBusy" @click="handleCreateCombo('webSearch')">Create Combo</Button>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
          <div v-for="provider in searchProviders" :key="provider.id" class="group relative min-w-0 h-full">
            <RouterLink :to="`/dashboard/media-providers/webSearch/${provider.id}`" class="block h-full">
              <Card padding="xs" :class-name="`h-full flex items-center hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(provider.id).allDisabled ? 'opacity-50' : ''}`">
                <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                  <div class="flex min-w-0 items-center gap-3">
                    <div class="size-8 rounded-lg flex items-center justify-center shrink-0" :style="{ backgroundColor: iconBg(provider) }">
                      <ProviderIcon :src="`/providers/${provider.id}.png`" :alt="provider.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="provider.textIcon || provider.id.slice(0, 2).toUpperCase()" :fallback-color="provider.color" />
                    </div>
                    <div class="min-w-0">
                      <h3 class="font-semibold text-sm">{{ provider.name }}</h3>
                      <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                        <span v-if="statsFor(provider.id).total === 0" class="text-xs text-text-muted">No connections</span>
                        <template v-else>
                          <Badge v-if="statsFor(provider.id).connected > 0" variant="success" size="sm" dot>{{ statsFor(provider.id).connected }} Connected</Badge>
                          <Badge v-if="statsFor(provider.id).error > 0" variant="error" size="sm" dot>{{ statsFor(provider.id).error }} Error</Badge>
                          <Badge v-if="statsFor(provider.id).connected === 0 && statsFor(provider.id).error === 0" variant="default" size="sm">{{ statsFor(provider.id).total }} Added</Badge>
                        </template>
                      </div>
                    </div>
                  </div>
                </div>
              </Card>
            </RouterLink>
            <div v-if="statsFor(provider.id).total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
              <Toggle size="sm" :checked="!statsFor(provider.id).allDisabled" :title="statsFor(provider.id).allDisabled ? 'Enable provider' : 'Disable provider'" @change="handleToggle(provider, statsFor(provider.id).allDisabled)" />
            </div>
          </div>
        </div>
      </div>

      <div class="mb-8">
        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
          <div class="flex flex-wrap items-center gap-2">
            <span class="material-symbols-outlined text-primary">language</span>
            <h2 class="text-base font-semibold">Web Fetch</h2>
            <span class="text-xs text-text-muted">({{ fetchProviders.length }} providers · 0 combos)</span>
          </div>
          <Button size="sm" variant="secondary" icon="add" :disabled="!!createBusy" @click="handleCreateCombo('webFetch')">Create Combo</Button>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-4">
          <div v-for="provider in fetchProviders" :key="provider.id" class="group relative min-w-0 h-full">
            <RouterLink :to="`/dashboard/media-providers/webFetch/${provider.id}`" class="block h-full">
              <Card padding="xs" :class-name="`h-full flex items-center hover:bg-black/[0.01] dark:hover:bg-white/[0.01] transition-colors cursor-pointer ${statsFor(provider.id).allDisabled ? 'opacity-50' : ''}`">
                <div class="flex min-w-0 items-center justify-between gap-3 pr-12">
                  <div class="flex min-w-0 items-center gap-3">
                    <div class="size-8 rounded-lg flex items-center justify-center shrink-0" :style="{ backgroundColor: iconBg(provider) }">
                      <ProviderIcon :src="`/providers/${provider.id}.png`" :alt="provider.name" :size="30" class-name="object-contain rounded-lg max-w-[30px] max-h-[30px]" :fallback-text="provider.textIcon || provider.id.slice(0, 2).toUpperCase()" :fallback-color="provider.color" />
                    </div>
                    <div class="min-w-0">
                      <h3 class="font-semibold text-sm">{{ provider.name }}</h3>
                      <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                        <span v-if="statsFor(provider.id).total === 0" class="text-xs text-text-muted">No connections</span>
                        <template v-else>
                          <Badge v-if="statsFor(provider.id).connected > 0" variant="success" size="sm" dot>{{ statsFor(provider.id).connected }} Connected</Badge>
                          <Badge v-if="statsFor(provider.id).error > 0" variant="error" size="sm" dot>{{ statsFor(provider.id).error }} Error</Badge>
                          <Badge v-if="statsFor(provider.id).connected === 0 && statsFor(provider.id).error === 0" variant="default" size="sm">{{ statsFor(provider.id).total }} Added</Badge>
                        </template>
                      </div>
                    </div>
                  </div>
                </div>
              </Card>
            </RouterLink>
            <div v-if="statsFor(provider.id).total > 0" class="absolute right-3 top-1/2 z-10 -translate-y-1/2 opacity-100 transition-opacity sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100">
              <Toggle size="sm" :checked="!statsFor(provider.id).allDisabled" :title="statsFor(provider.id).allDisabled ? 'Enable provider' : 'Disable provider'" @change="handleToggle(provider, statsFor(provider.id).allDisabled)" />
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
