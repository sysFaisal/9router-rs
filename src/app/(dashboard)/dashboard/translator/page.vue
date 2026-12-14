<!-- ponytail: port visual 1:1 dari 9router translator/page.js. Editor Monaco asal (@monaco-editor/react + MONACO_VS_PATH) belum terport Vue — diganti tampilan statis setara di file ini (nomor baris + pre readonly, tinggi 400px). Semua tombol asal yang memanggil /api/translator/* (Load/Translate/Send) dibuat disabled no-op; meta provider/model asal berasal dari respons API detect — ditampilkan dari previewMeta lokal. -->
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

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewMeta = { provider: "preview-provider", model: "preview-model", sourceFormat: "openai", targetFormat: "preview-provider" };

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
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

const { copy } = useCopyToClipboard();

function toggle(id) {
  expanded.value = { ...expanded.value, [id]: !expanded.value[id] };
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
  if (stepId === 1) return { label: "→ OpenAI", icon: "arrow_forward" };
  if (stepId === 3) return { label: "→ Target", icon: "arrow_forward" };
  if (stepId === 4) return { label: "Send", icon: "send" };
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
    <div v-if="previewMeta" class="flex items-center gap-2 flex-wrap justify-end">
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-blue-500/10 text-blue-500">
        <span class="text-text-muted/70 font-sans text-[10px]">src:</span>{{ previewMeta.sourceFormat }}
      </span>
      <span class="material-symbols-outlined text-text-muted text-[14px]">arrow_forward</span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-orange-500/10 text-orange-500">
        <span class="text-text-muted/70 font-sans text-[10px]">dst:</span>{{ previewMeta.targetFormat }}
      </span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-green-500/10 text-green-600 dark:text-green-400">
        <span class="text-text-muted/70 font-sans text-[10px]">provider:</span>{{ previewMeta.provider }}
      </span>
      <span class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-xs font-mono bg-purple-500/10 text-purple-500">
        <span class="text-text-muted/70 font-sans text-[10px]">model:</span>{{ previewMeta.model }}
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
          <!-- ponytail: Load/Translate/Send asal memanggil API translator — disabled/no-op di slice statis, tanpa toast/alert sukses palsu. -->
          <Button size="sm" variant="ghost" icon="folder_open" :aria-label="`Load ${step.label}`" disabled />
          <Button v-if="getAction(step.id)" size="sm" :icon="getAction(step.id).icon" disabled>{{ getAction(step.id).label }}</Button>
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
          <!-- ponytail: Load/Translate/Send asal memanggil API translator — disabled/no-op di slice statis, tanpa toast/alert sukses palsu. -->
          <Button size="sm" variant="outline" icon="folder_open" disabled>Load</Button>
          <Button size="sm" variant="outline" icon="data_object" @click="handleFormat(step.id)">Format</Button>
          <Button size="sm" variant="outline" icon="content_copy" @click="handleCopy(step.id)">Copy</Button>
          <Button v-if="getAction(step.id)" size="sm" :icon="getAction(step.id).icon" disabled>{{ getAction(step.id).label }}</Button>
        </div>
      </template>
    </div>
  </Card>
</div>
</template>
