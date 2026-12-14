<!-- ponytail: port visual 1:1 dari 9router translator/page.js dengan editor diganti tampilan statis setara (nomor baris + pre readonly, tinggi 400px). Load/Translate/Send kini memanggil endpoint nyata /api/translator/load|translate|send (+save fire-and-forget) persis asal; backend Rust punya semua route ini. Level tambahan di luar Leptos: step 5/6/7 tidak punya tombol asal di Leptos (hanya Load disabled) — di port Vue ini umpan balik Send ditampilkan di step 5, sisa langkah adalah display lokal. -->
<script setup>
import { ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// 7 steps matching requestLogger files exactly (asal STEPS)
const STEPS = [
  { id: 1, label: "Client Request", file: "1_req_client.json", lang: "json", desc: "Raw request from client" },
  { id: 2, label: "Source Body", file: "2_req_source.json", lang: "json", desc: "After initial conversion" },
  { id: 3, label: "OpenAI Intermediate", file: "3_req_openai.json", lang: "json", desc: "source → openai" },
  { id: 4, label: "Target Request", file: "4_req_target.json", lang: "json", desc: "openai → target + URL + headers" },
  { id: 5, label: "Provider Response", file: "5_res_provider.txt", lang: "text", desc: "Raw SSE from provider" },
  { id: 6, label: "OpenAI Response", file: "6_res_openai.txt", lang: "text", desc: "target → openai (response)" },
  { id: 7, label: "Client Response", file: "7_res_client.txt", lang: "text", desc: "Final response to client" },
];

// ponytail: preview awal persis asal; diganti meta nyata dari translate step 1 setelah Load step 1.
const previewMeta = { provider: "preview-provider", model: "preview-model", sourceFormat: "openai", targetFormat: "preview-provider" };
const previewContents = {
  1: '{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}',
  2: '{"timestamp":"preview","headers":{},"body":{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}}',
  3: '{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}',
  4: '{"provider":"preview-provider","model":"preview-model","body":{"model":"preview-model","messages":[{"role":"user","content":"preview"}]}}',
  5: "data: preview provider response",
  6: "data: preview openai response",
  7: "preview client response",
};

const contents = ref({ ...previewContents });
const expanded = ref({ 1: true });
const loading = ref({});
const meta = ref({ ...previewMeta });

const { copy } = useCopyToClipboard();

function toggle(id) {
  expanded.value = { ...expanded.value, [id]: !expanded.value[id] };
}

function openNext(nextId) {
  const next = {};
  for (const s of STEPS) next[s.id] = false;
  next[nextId] = true;
  expanded.value = next;
}

async function postJson(path, body) {
  const res = await fetch(path, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok || data.success === false) throw new Error(data.error || data.message || `Request failed (${res.status})`);
  return data;
}

// ponytail: save fire-and-forget persis asal (catch diam), tidak memblokir alur.
function save(file, content) {
  fetch("/api/translator/save", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ file, content }),
  }).catch(() => {});
}

async function detectMeta(rawContent) {
  try {
    const body = typeof rawContent === "string" ? JSON.parse(rawContent) : rawContent;
    const data = await postJson("/api/translator/translate", { step: 1, body });
    if (data.result) meta.value = data.result;
  } catch { /* ignore, persis asal */ }
}

async function handleLoad(stepId) {
  const step = STEPS.find((s) => s.id === stepId);
  loading.value = { ...loading.value, [`load-${stepId}`]: true };
  try {
    const res = await fetch(`/api/translator/load?file=${encodeURIComponent(step.file)}`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (data.success) {
      contents.value = { ...contents.value, [stepId]: data.content };
      if (stepId === 1) await detectMeta(data.content);
    } else {
      alert(data.error || "File not found");
    }
  } catch (e) {
    alert(e.message);
  }
  loading.value = { ...loading.value, [`load-${stepId}`]: false };
}

// Step 1 → Step 3: source → OpenAI intermediate
async function handleToOpenAI() {
  loading.value = { ...loading.value, toOpenAI: true };
  try {
    const raw = contents.value[1];
    const body = JSON.parse(raw);
    save("1_req_client.json", raw);
    save("2_req_source.json", JSON.stringify({ timestamp: new Date().toISOString(), headers: {}, body: body.body || body }, null, 2));
    const data = await postJson("/api/translator/translate", { step: 2, body });
    contents.value = { ...contents.value, 3: JSON.stringify(data.result.body, null, 2) };
    openNext(3);
  } catch (e) { alert(e.message); }
  loading.value = { ...loading.value, toOpenAI: false };
}

const SECRET_HEADER_RE = /authorization|cookie|api[-_]?key|x-api-key|token/i;

// SECURITY: header hasil build backend dapat memuat kredensial; sensor nilai header sensitif sebelum ditampilkan (target request body tetap utuh untuk Send).
function redactHeaders(value) {
  if (!value || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(redactHeaders);
  const out = {};
  for (const [k, v] of Object.entries(value)) {
    out[k] = SECRET_HEADER_RE.test(k) && typeof v === "string" ? "[redacted]" : redactHeaders(v);
  }
  return out;
}

// Step 3 → Step 4: OpenAI → target + build URL/headers
async function handleToTarget() {
  loading.value = { ...loading.value, toTarget: true };
  try {
    const raw = contents.value[3];
    const openaiBody = JSON.parse(raw);
    save("3_req_openai.json", raw);
    const data = await postJson("/api/translator/translate", {
      step: 3,
      body: { ...openaiBody, provider: meta.value.provider, model: meta.value.model },
    });
    const display = { ...data.result, headers: redactHeaders(data.result.headers), provider: meta.value.provider, model: meta.value.model };
    contents.value = { ...contents.value, 4: JSON.stringify(display, null, 2) };
    openNext(4);
  } catch (e) { alert(e.message); }
  loading.value = { ...loading.value, toTarget: false };
}

// Step 4 → Step 5: send to provider via executor
async function handleSend() {
  loading.value = { ...loading.value, send: true };
  try {
    const raw = contents.value[4];
    const step4 = JSON.parse(raw);
    save("4_req_target.json", raw);
    const provider = step4.provider || meta.value.provider;
    const model = step4.model || meta.value.model;
    if (!provider || !model) {
      alert("Missing provider or model. Please run step 1 first to detect them.");
      return;
    }
    const res = await fetch("/api/translator/send", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ provider, model, body: step4.body || step4 }),
    });
    if (!res.ok) {
      const err = await res.json().catch(() => ({ error: res.statusText }));
      alert(err.error || "Send failed");
      return;
    }
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let full = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      full += decoder.decode(value, { stream: true });
    }
    contents.value = { ...contents.value, 5: full };
    openNext(5);
    save("5_res_provider.txt", full);
  } catch (e) {
    alert(e.message);
  } finally {
    loading.value = { ...loading.value, send: false };
  }
}

function handleCopy(id) {
  if (!contents.value[id]) return;
  copy(contents.value[id], `translator-step-${id}`);
}

function handleFormat(id) {
  try {
    const obj = JSON.parse(contents.value[id]);
    contents.value = { ...contents.value, [id]: JSON.stringify(obj, null, 2) };
  } catch { /* not JSON, skip */ }
}

function lineNumbers(content) {
  const lines = (content || "").split("\n");
  return Array.from({ length: lines.length || 1 }, (_, i) => i + 1).join("\n");
}

function getAction(stepId) {
  if (stepId === 1) return { label: "→ OpenAI", icon: "arrow_forward", handler: handleToOpenAI, loadingKey: "toOpenAI" };
  if (stepId === 3) return { label: "→ Target", icon: "arrow_forward", handler: handleToTarget, loadingKey: "toTarget" };
  if (stepId === 4) return { label: "Send", icon: "send", handler: handleSend, loadingKey: "send" };
  return null;
}
</script>

<template>
<div class="p-8 space-y-3">
  <div class="flex items-center justify-between mb-2">
    <div>
      <h1 class="text-2xl font-bold text-text-main">Translator Debug</h1>
      <p class="text-sm text-text-muted mt-1">Replay request flow — matches log files</p>
    </div>
    <div v-if="meta" class="flex items-center gap-2 flex-wrap justify-end">
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-blue-500/10 text-blue-500">
        <span class="text-text-muted/70 font-sans text-[10px]">src:</span>{{ meta.sourceFormat }}
      </span>
      <span class="material-symbols-outlined text-text-muted text-[14px]">arrow_forward</span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-orange-500/10 text-orange-500">
        <span class="text-text-muted/70 font-sans text-[10px]">dst:</span>{{ meta.targetFormat }}
      </span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-green-500/10 text-green-600 dark:text-green-400">
        <span class="text-text-muted/70 font-sans text-[10px]">provider:</span>{{ meta.provider }}
      </span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-purple-500/10 text-purple-500">
        <span class="text-text-muted/70 font-sans text-[10px]">model:</span>{{ meta.model }}
      </span>
    </div>
  </div>

  <Card v-for="step in STEPS" :key="step.id">
    <div class="p-4 space-y-3">
      <div class="flex items-center justify-between">
        <button
          type="button"
          :aria-expanded="Boolean(expanded[step.id])"
          class="flex items-center gap-2 flex-1 text-left group"
          @click="toggle(step.id)"
        >
          <span class="material-symbols-outlined text-[20px] text-text-muted group-hover:text-primary transition-colors">
            {{ expanded[step.id] ? "expand_more" : "chevron_right" }}
          </span>
          <span class="text-xs font-mono text-text-muted w-4">{{ step.id }}</span>
          <h3 class="text-sm font-semibold text-text-main">{{ step.label }}</h3>
          <span class="text-xs text-text-muted font-mono">{{ step.file }}</span>
          <span v-if="contents[step.id]" class="text-xs text-green-600 dark:text-green-400">({{ contents[step.id].length }} chars)</span>
        </button>
        <div v-if="!expanded[step.id]" class="flex gap-1 shrink-0">
          <Button size="sm" variant="ghost" icon="folder_open" :aria-label="`Load ${step.label}`" :loading="loading[`load-${step.id}`]" @click="handleLoad(step.id)">Load {{ step.label }}</Button>
          <Button v-if="getAction(step.id)" size="sm" :icon="getAction(step.id).icon" :loading="loading[getAction(step.id).loadingKey]" @click="getAction(step.id).handler">{{ getAction(step.id).label }}</Button>
        </div>
      </div>

      <template v-if="expanded[step.id]">
        <!-- ponytail: Editor Monaco asal belum terport Vue — tampilan statis readonly setara (border rounded-lg, tinggi 400px). -->
        <div class="border border-border rounded-lg overflow-hidden">
          <div class="flex h-[400px] overflow-auto bg-surface-2 font-mono text-xs leading-5">
            <pre aria-hidden="true" class="shrink-0 select-none overflow-hidden px-3 py-2 text-right text-text-muted whitespace-pre">{{ lineNumbers(contents[step.id] || "") }}</pre>
            <pre :data-language="step.lang === 'text' ? 'plaintext' : 'json'" class="flex-1 overflow-hidden px-2 py-2 text-text-main whitespace-pre">{{ contents[step.id] || "" }}</pre>
          </div>
        </div>
        <div class="flex gap-2 flex-wrap">
          <Button size="sm" variant="outline" icon="folder_open" :loading="loading[`load-${step.id}`]" @click="handleLoad(step.id)">Load</Button>
          <Button size="sm" variant="outline" icon="data_object" @click="handleFormat(step.id)">Format</Button>
          <Button size="sm" variant="outline" icon="content_copy" @click="handleCopy(step.id)">Copy</Button>
          <Button v-if="getAction(step.id)" size="sm" :icon="getAction(step.id).icon" :loading="loading[getAction(step.id).loadingKey]" @click="getAction(step.id).handler">{{ getAction(step.id).label }}</Button>
        </div>
      </template>
    </div>
  </Card>
</div>
</template>
