<!-- ponytail: port dari 9router media-providers/combo/[id]/page.js mengikuti Leptos MediaComboPage ringkas. Combo dimuat dari GET /api/combos nyata (fallback "My Combo" kosong); rename PUT /api/combos/{id}; Delete DELETE /api/combos/{id} lalu navigasi /dashboard/media-providers/web; Add Provider nyata lewat PUT /api/combos/{id}; Test Example memanggil gateway nyata dengan path /v1/... langsung tanpa tambahan prefix /api sesuai proxy.rs; Usage Logs tetap teks lokal karena tidak ada route usage per-combo di halaman ini. -->
<script setup>
import { onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Input from "@/shared/components/Input.vue";
import Toggle from "@/shared/components/Toggle.vue";

const route = useRoute();
const router = useRouter();
const combo = ref(null);
const name = ref("My Combo");
const roundRobin = ref(false);
const providers = ref([]);
const saveBusy = ref(false);
const deleteBusy = ref(false);
const pageError = ref("");

const testing = ref(false);
const testError = ref("");
const testResult = ref(null);
const modelInput = ref("");
const addBusy = ref(false);
const comboKind = ref("webFetch");
const EXAMPLE_PATHS_LOCAL = { webSearch: "/v1/search", webFetch: "/v1/web/fetch", image: "/v1/images/generations", tts: "/v1/audio/speech" };
const EXAMPLE_BODIES_LOCAL = {
  webSearch: (n) => ({ model: n, query: "What is the latest news about AI?", search_type: "web", max_results: 5 }),
  webFetch: (n) => ({ model: n, url: "https://example.com", format: "markdown" }),
  image: (n) => ({ model: n, prompt: "A cute cat playing piano", n: 1, size: "1024x1024" }),
  tts: (n) => ({ model: n, input: "Hello, this is a test.", voice: "alloy" }),
};
function entryValue(entry) {
  if (typeof entry === "string" && entry) return entry;
  if (entry && typeof entry === "object") {
    const pid = entry.providerId || entry.provider || "";
    if (pid && entry.model) return `${pid}/${entry.model}`;
    return pid || entry.model || "";
  }
  return "";
}
async function saveComboPatch(patch) {
  if (!combo.value) return false;
  try {
    const res = await fetch(`/api/combos/${encodeURIComponent(String(combo.value.id))}`, { method: "PUT", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(patch) });
    if (!res.ok) { const b = await res.json().catch(() => null); pageError.value = (typeof b?.error === "string" && b.error.trim()) ? b.error : (b?.error?.message || "Permintaan gagal. Silakan coba lagi."); return false; }
    const data = await res.json().catch(() => ({}));
    if (data && typeof data === "object") combo.value = { ...combo.value, ...data };
    return true;
  } catch { pageError.value = "Tidak dapat terhubung ke server."; return false; }
}
async function handleAddProvider() {
  const value = modelInput.value.trim();
  if (!value || !combo.value || addBusy.value) return;
  if (providers.value.some((e) => entryValue(e) === value)) return;
  addBusy.value = true; pageError.value = "";
  const next = [...providers.value, { providerId: value.includes("/") ? value.slice(0, value.indexOf("/")) : value, providerName: value.includes("/") ? value.slice(0, value.indexOf("/")) : value, model: value.includes("/") ? value.slice(value.indexOf("/") + 1) : "" }];
  const prev = providers.value;
  providers.value = next;
  const ok = await saveComboPatch({ models: next.map(entryValue) });
  if (!ok) providers.value = prev;
  else modelInput.value = "";
  addBusy.value = false;
}
async function handleRemoveProvider(idx) {
  const next = providers.value.filter((_, i) => i !== idx);
  const prev = providers.value;
  providers.value = next;
  if (!(await saveComboPatch({ models: next.map(entryValue) }))) providers.value = prev;
}
async function handleRunTest() {
  if (testing.value) return;
  testing.value = true; testResult.value = null; testError.value = "";
  if (testResult.value?.audioUrl) { try { URL.revokeObjectURL(testResult.value.audioUrl); } catch {} }
  const start = Date.now();
  try {
    const path = EXAMPLE_PATHS_LOCAL[comboKind.value] || EXAMPLE_PATHS_LOCAL.webFetch;
    const body = (EXAMPLE_BODIES_LOCAL[comboKind.value] || EXAMPLE_BODIES_LOCAL.webFetch)(name.value);
    const res = await fetch(path, { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
    const latencyMs = Date.now() - start;
    if (!res.ok) {
      const d = await res.json().catch(() => ({}));
      testError.value = d?.error?.message || d?.error || `HTTP ${res.status}`;
      testResult.value = { json: JSON.stringify(d, null, 2), latencyMs };
      return;
    }
    const ctype = res.headers.get("content-type") || "";
    if (ctype.startsWith("image/")) { const blob = await res.blob(); testResult.value = { imageUrl: URL.createObjectURL(blob), latencyMs }; return; }
    if (ctype.startsWith("audio/") || ctype === "application/octet-stream") { const blob = await res.blob(); testResult.value = { audioUrl: URL.createObjectURL(blob), latencyMs }; return; }
    const data = await res.json().catch(() => ({}));
    const first = data?.data?.[0];
    const imageUrl = first?.b64_json ? `data:image/png;base64,${first.b64_json}` : (first?.url || "");
    testResult.value = { json: JSON.stringify(data, null, 2), imageUrl, latencyMs };
  } catch (err) { testError.value = err?.message || "Network error"; }
  finally { testing.value = false; }
}

function parseModels(raw) {
  let list = [];
  if (Array.isArray(raw)) list = raw;
  else if (typeof raw === "string") {
    try { const parsed = JSON.parse(raw); if (Array.isArray(parsed)) list = parsed; } catch { list = []; }
  }
  return list.map((entry) => {
    if (typeof entry === "string") {
      const slash = entry.indexOf("/");
      return slash === -1 ? { providerId: entry, providerName: entry, model: "" } : { providerId: entry.slice(0, slash), providerName: entry.slice(0, slash), model: entry.slice(slash + 1) };
    }
    if (entry && typeof entry === "object") {
      return {
        providerId: typeof entry.providerId === "string" ? entry.providerId : typeof entry.provider === "string" ? entry.provider : "",
        providerName: typeof entry.providerName === "string" ? entry.providerName : undefined,
        model: typeof entry.model === "string" ? entry.model : undefined,
      };
    }
    return { providerId: String(entry), providerName: String(entry), model: "" };
  });
}

async function loadCombo() {
  try {
    const res = await fetch("/api/combos", { credentials: "same-origin" });
    if (!res.ok) return;
    const data = await res.json();
    const combos = Array.isArray(data?.combos) ? data.combos : [];
    const found = combos.find((c) => c && String(c.id) === String(route.params.id)) || combos.find((c) => c && String(c.name) === String(route.params.id));
    if (!found) return;
    combo.value = found;
    if (typeof found.name === "string" && found.name.trim()) name.value = found.name;
    providers.value = parseModels(found.models);
    if (typeof found.kind === "string" && found.kind.trim()) comboKind.value = found.kind;
  } catch { /* ponytail: fallback lokal */ }
}
onMounted(loadCombo);

async function onRoundRobinChange(enabled) {
  roundRobin.value = enabled;
  if (combo.value) await saveComboPatch({ roundRobin: enabled });
}
async function saveName() {
  if (!combo.value || saveBusy.value) return;
  const next = name.value.trim();
  if (!next || next === combo.value.name) return;
  saveBusy.value = true;
  pageError.value = "";
  try {
    const res = await fetch(`/api/combos/${encodeURIComponent(String(combo.value.id))}`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: next }),
    });
    if (!res.ok) {
      const body = await res.json().catch(() => null);
      pageError.value = typeof body?.error === "string" && body.error.trim() ? body.error : "Permintaan gagal. Silakan coba lagi.";
      name.value = combo.value.name;
      return;
    }
    combo.value = { ...combo.value, name: next };
  } catch {
    pageError.value = "Tidak dapat terhubung ke server.";
    name.value = combo.value.name;
  } finally {
    saveBusy.value = false;
  }
}

async function handleDelete() {
  if (!combo.value || deleteBusy.value) return;
  deleteBusy.value = true;
  pageError.value = "";
  try {
    const res = await fetch(`/api/combos/${encodeURIComponent(String(combo.value.id))}`, { method: "DELETE", credentials: "same-origin" });
    if (!res.ok) {
      const body = await res.json().catch(() => null);
      pageError.value = typeof body?.error === "string" && body.error.trim() ? body.error : "Permintaan gagal. Silakan coba lagi.";
      return;
    }
    router.push("/dashboard/media-providers/web");
  } catch {
    pageError.value = "Tidak dapat terhubung ke server.";
  } finally {
    deleteBusy.value = false;
  }
}

</script>

<template>
  <div class="flex flex-col gap-6">
    <p v-if="pageError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ pageError }}</p>

    <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
      <div class="flex items-center gap-3 min-w-0">
        <a href="/dashboard/media-providers/web" class="text-text-muted hover:text-primary">
          <span class="material-symbols-outlined">arrow_back</span>
          Web Providers
        </a>
        <div class="size-10 rounded-lg bg-brand-500/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-primary">layers</span>
        </div>
        <div class="min-w-0">
          <p class="text-xs text-text-muted">Web Fetch Combo</p>
          <code class="text-lg font-semibold font-mono">{{ name }}</code>
        </div>
      </div>
      <Button variant="outline" icon="delete" :disabled="!combo || deleteBusy" @click="handleDelete">Delete</Button>
    </div>

    <Card>
      <h2 class="text-lg font-semibold mb-3">Settings</h2>
      <div class="flex flex-col gap-4">
        <div>
          <Input label="Combo Name" v-model="name" :disabled="saveBusy" @blur="saveName" @keydown.enter.prevent="saveName" />
          <p class="text-[10px] text-text-muted mt-0.5">Only letters, numbers, -, _ and .</p>
        </div>
        <div class="flex items-center justify-between">
          <div>
            <p class="text-sm font-medium">Round Robin</p>
            <p class="text-xs text-text-muted">Rotate providers across requests instead of strict fallback order.</p>
          </div>
          <Toggle :checked="roundRobin" @change="onRoundRobinChange($event)" />
        </div>
      </div>
    </Card>

    <Card>
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
        <div>
          <h2 class="text-lg font-semibold">Providers</h2>
          <p class="text-xs text-text-muted">Tried in order (top-down) or rotated when round-robin is on.</p>
        </div>
        <div class="flex items-center gap-2"><input v-model="modelInput" type="text" placeholder="provider/model" class="w-44 px-2 py-1.5 text-xs border border-border rounded-lg bg-background focus:outline-none" @keydown.enter="handleAddProvider" /><Button size="sm" icon="add" :disabled="addBusy || !modelInput.trim() || !combo" @click="handleAddProvider">Add Provider</Button></div>
      </div>
      <div v-if="providers.length === 0" class="text-center py-6 border border-dashed border-border rounded-xl text-text-muted text-sm">
        No providers yet.
      </div>
      <div v-else class="flex flex-col gap-2">
        <div v-for="(entry, idx) in providers" :key="`${entry.providerId}-${entry.model || ''}-${idx}`" class="flex items-center gap-3 p-2 rounded-lg bg-black/[0.02] dark:bg-white/[0.02]">
          <span class="text-xs text-text-muted w-5 text-center">{{ idx + 1 }}</span>
          <div class="min-w-0 flex-1">
            <div class="text-sm font-medium truncate">{{ entry.providerName || entry.providerId }}</div>
            <code v-if="entry.model" class="text-[10px] text-text-muted font-mono truncate block">{{ entry.model }}</code>
          </div>
          <button type="button" class="p-1 rounded hover:bg-red-500/10 text-red-500" title="Remove provider" @click="handleRemoveProvider(idx)">
            <span class="material-symbols-outlined text-sm">close</span>
          </button>
        </div>
      </div>
    </Card>

    <Card>
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mb-3">
        <h2 class="text-lg font-semibold">Test Example</h2>
        <Button size="sm" icon="play_arrow" :disabled="testing" @click="handleRunTest">
          {{ testing ? "Running..." : "Run" }}
        </Button>
      </div>
      <pre class="text-xs font-mono bg-black/[0.03] dark:bg-white/[0.03] p-3 rounded-lg overflow-x-auto whitespace-pre-wrap break-all">
        curl -X POST http://localhost:20228/v1/web/fetch \
          -H "Content-Type: application/json" \
          -H "Authorization: Bearer YOUR_KEY" \
          -d '{"model": "My Combo", "url": "https://example.com", "format": "markdown"}'
      </pre>
      <p v-if="testError" class="mt-3 text-xs text-red-500 break-words">Failed to test: {{ testError }}</p>
      <img v-if="testResult?.imageUrl" :src="testResult.imageUrl" alt="result" class="mt-3 max-w-full rounded-lg" />
      <audio v-if="testResult?.audioUrl" :src="testResult.audioUrl" controls class="mt-3" />
      <pre v-if="testResult?.json" class="mt-3 text-xs font-mono bg-black/[0.03] dark:bg-white/[0.03] p-3 rounded-lg overflow-x-auto whitespace-pre-wrap break-all">{{ testResult.json }}</pre>
      <div v-if="testResult" class="mt-3 flex flex-col gap-3">
        <span v-if="testResult.latencyMs != null" class="text-[11px] text-text-muted">⚡ {{ testResult.latencyMs }}ms</span>
      </div>
    </Card>

    <Card>
      <h2 class="text-lg font-semibold mb-3">Usage Logs</h2>
      <p class="text-xs text-text-muted italic">No usage yet.</p>
    </Card>
  </div>
</template>
