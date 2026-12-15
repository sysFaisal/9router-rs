<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/components/SttExampleCard.js. Run memanggil gateway nyata POST /v1/audio/transcriptions (tanpa prefix /api) dengan FormData dan header Authorization dari input API key bila diisi; Copy menyalin teks curl lokal (kunci hanya ditampilkan ter-mask, tunnel hanya untuk cuplikan); daftar alias/model dan panel Response contoh tetap data katalog backend nyata. -->
<script setup>
import { computed, ref, onMounted } from "vue";
import Card from "@/shared/components/Card.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const props = defineProps({
  providerId: { type: String, required: true },
});

// ponytail: alias dari GET /api/providers/catalog (field alias backend);
// daftar model per-kind dari GET /v1/models (model dengan prefix alias).
// Katalog backend bisa tidak membawa model media per-kind -> daftar kosong jujur.
const catalogAliasById = ref({});
const catalogModelsByAlias = ref({});
const aliasLoadError = ref("");
async function loadMediaCatalog() {
  try {
    const [catRes, v1Res] = await Promise.all([
      fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" }),
      fetch("/v1/models", { credentials: "same-origin" }),
    ]);
    const catData = await catRes.json().catch(() => null);
    if (!catRes.ok) throw new Error(catData?.error ? String(catData.error) : `HTTP ${catRes.status}`);
    if (!catData || !Array.isArray(catData.providers)) throw new Error("Invalid provider catalog response");
    const byId = {};
    for (const pr of catData.providers) {
      if (pr && String(pr.id || "").trim()) byId[String(pr.id)] = String(pr.alias || pr.id);
    }
    catalogAliasById.value = byId;
    const v1Data = await v1Res.json().catch(() => null);
    const items = v1Res.ok && v1Data ? (Array.isArray(v1Data) ? v1Data : Array.isArray(v1Data.data) ? v1Data.data : []) : [];
    const byAlias = {};
    for (const item of items) {
      const id = typeof item?.id === "string" ? item.id : "";
      if (!id || !id.includes("/")) continue;
      const alias = id.slice(0, id.indexOf("/"));
      const mid = id.slice(id.indexOf("/") + 1);
      (byAlias[alias] ||= []).push({ id: mid, name: mid });
    }
    catalogModelsByAlias.value = byAlias;
  } catch (e) {
    catalogAliasById.value = {};
    catalogModelsByAlias.value = {};
    aliasLoadError.value = e?.message || "Failed to load provider catalog";
  }
}
onMounted(loadMediaCatalog);

const sttModels = computed(() => catalogModelsByAlias.value[providerAlias.value] || catalogModelsByAlias.value[props.providerId] || []);
const selectedModel = ref(sttModels.value[0]?.id ?? "");
const selectedModelObj = computed(() => sttModels.value.find((m) => m.id === selectedModel.value));
const allowedParams = computed(() => (Array.isArray(selectedModelObj.value?.params) ? selectedModelObj.value.params : []));
const responseFormats = computed(() => selectedModelObj.value?.responseFormats || ["json", "text", "srt", "verbose_json", "vtt"]);

const audioFileName = ref("");
const audioFile = ref(null);
const running = ref(false);
const result = ref(null);
const language = ref("");
const prompt = ref("");
const responseFormat = ref("json");
const temperature = ref("");
const granularity = ref("");
const tagAudioEvents = ref(false);
const diarize = ref(false);
const numSpeakers = ref("");
const apiKey = ref("");
const useTunnel = ref(false);
const localEndpoint = ref(typeof window !== "undefined" ? window.location.origin : "");
const tunnelEndpoint = ref("");
const error = ref("");
const { copied: copiedCurl, copy: copyCurl } = useCopyToClipboard();

const endpoint = computed(() => (useTunnel.value ? tunnelEndpoint.value : localEndpoint.value));
const modelFull = computed(() => (selectedModel.value ? `${providerAlias.value}/${selectedModel.value}` : ""));
const maskedKey = computed(() =>
  apiKey.value ? `${apiKey.value.slice(0, 8)}${"•".repeat(Math.min(20, Math.max(0, apiKey.value.length - 8)))}` : "",
);
const curlSnippet = computed(
  () =>
    `curl -X POST ${endpoint.value}/v1/audio/transcriptions \\\n  -H "Authorization: Bearer ${apiKey.value || "YOUR_KEY"}" \\\n  -F "file=@${audioFileName.value || "audio.mp3"}" \\\n  -F "model=${modelFull.value}"${allowedParams.value.includes("language") && language.value ? ` \\\n  -F "language=${language.value}"` : ""}${allowedParams.value.includes("response_format") ? ` \\\n  -F "response_format=${responseFormat.value}"` : ""}${allowedParams.value.includes("temperature") && temperature.value ? ` \\\n  -F "temperature=${temperature.value}"` : ""}${allowedParams.value.includes("prompt") && prompt.value ? ` \\\n  -F "prompt=${prompt.value}"` : ""}${allowedParams.value.includes("timestamps_granularity") && granularity.value ? ` \\\n  -F "timestamps_granularity=${granularity.value}"` : ""}${allowedParams.value.includes("tag_audio_events") && tagAudioEvents.value ? ` \\\n  -F "tag_audio_events=true"` : ""}${allowedParams.value.includes("diarize") && diarize.value ? ` \\\n  -F "diarize=true"` : ""}${allowedParams.value.includes("num_speakers") && !diarize.value && numSpeakers.value ? ` \\\n  -F "num_speakers=${numSpeakers.value}"` : ""}`,
);
const resultStr = `{\n  "text": "Hello world..."\n}`;

function onAudioChange(e) {
  const file = e.target.files?.[0];
  audioFile.value = file || null;
  audioFileName.value = file ? file.name : "";
}
async function handleRun() {
  if (!audioFile.value || !modelFull.value || running.value) return;
  running.value = true; error.value = ""; result.value = null;
  const start = Date.now();
  try {
    const fd = new FormData();
    fd.append("file", audioFile.value);
    fd.append("model", modelFull.value);
    if (allowedParams.value.includes("language") && language.value) fd.append("language", language.value);
    if (allowedParams.value.includes("response_format")) fd.append("response_format", responseFormat.value);
    if (allowedParams.value.includes("temperature") && temperature.value) fd.append("temperature", temperature.value);
    if (allowedParams.value.includes("prompt") && prompt.value) fd.append("prompt", prompt.value);
    if (allowedParams.value.includes("timestamps_granularity") && granularity.value) fd.append("timestamps_granularity", granularity.value);
    if (allowedParams.value.includes("tag_audio_events") && tagAudioEvents.value) fd.append("tag_audio_events", "true");
    if (allowedParams.value.includes("diarize") && diarize.value) fd.append("diarize", "true");
    if (allowedParams.value.includes("num_speakers") && !diarize.value && numSpeakers.value) fd.append("num_speakers", numSpeakers.value);
    const headers = {};
    if (apiKey.value) headers["Authorization"] = `Bearer ${apiKey.value}`;
    const res = await fetch("/v1/audio/transcriptions", { method: "POST", credentials: "same-origin", headers, body: fd });
    const latencyMs = Date.now() - start;
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { error.value = data?.error?.message || data?.error || `HTTP ${res.status}`; return; }
    result.value = { data, latencyMs };
  } catch (err) { error.value = err?.message || "Network error"; }
  finally { running.value = false; }
}
</script>

<template>
  <div>
  <p v-if="aliasLoadError" role="alert" class="text-xs text-red-500 mb-3">{{ aliasLoadError }}</p>
  <Card>
    <h2 class="text-lg font-semibold mb-4">Example</h2>
    <div class="flex flex-col gap-2.5">
      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-if="sttModels.length > 0"
            v-model="selectedModel"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option v-for="m in sttModels" :key="m.id" :value="m.id">{{ m.name || m.id }}</option>
          </select>
          <input
            v-else
            v-model="selectedModel"
            placeholder="Enter model id"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
          />
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Endpoint</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
            <span class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate">{{ endpoint }}/v1/audio/transcriptions</span>
            <button
              v-if="tunnelEndpoint"
              type="button"
              :title="useTunnel ? 'Using tunnel' : 'Using local'"
              :class="useTunnel ? 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-brand-500/40 bg-brand-500/10 text-primary' : 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-border text-text-muted hover:text-primary'"
              @click="useTunnel = !useTunnel"
            >
              <span class="material-symbols-outlined text-[14px]">wifi_tethering</span>
              Tunnel
            </button>
          </div>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">API Key</span>
        <div class="w-full min-w-0 flex-1">
          <span class="px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate block">
            <template v-if="maskedKey">{{ maskedKey }}</template>
            <span v-else class="text-text-muted italic">No key configured</span>
          </span>
        </div>
      </label>

      <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Audio File</span>
        <div class="w-full min-w-0 flex-1">
          <div class="flex flex-col gap-2">
            <input
              type="file"
              accept="audio/*,video/mp4,.m4a,.mp3,.wav,.ogg,.flac,.webm,.opus"
              class="w-full text-xs text-text-muted file:mr-2 file:py-1 file:px-2.5 file:rounded-lg file:border file:border-border file:bg-background file:text-text-main hover:file:bg-sidebar file:cursor-pointer"
              @change="onAudioChange"
            />
            <span v-if="audioFileName" class="text-xs text-text-muted font-mono">{{ audioFileName }}</span>
          </div>
        </div>
      </label>

      <label v-if="allowedParams.includes('language')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Language</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="language"
            placeholder="e.g. en, vi, ja (auto-detect if empty)"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
          />
        </div>
      </label>

      <label v-if="allowedParams.includes('prompt')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Prompt</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="prompt"
            placeholder="optional context to improve accuracy"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          />
        </div>
      </label>

      <label v-if="allowedParams.includes('temperature')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Temperature</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="temperature"
            type="number"
            step="0.1"
            min="0"
            max="1"
            placeholder="0 - 1 (default 0)"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          />
        </div>
      </label>

      <label v-if="allowedParams.includes('response_format')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Response Format</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="responseFormat"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option v-for="format in responseFormats" :key="format" :value="format">{{ format }}</option>
          </select>
        </div>
      </label>

      <label v-if="allowedParams.includes('timestamps_granularity')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Timestamps</span>
        <div class="w-full min-w-0 flex-1">
          <select
            v-model="granularity"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
          >
            <option value="">provider default</option>
            <option value="word">word</option>
            <option value="character">character</option>
            <option value="none">none</option>
          </select>
        </div>
      </label>

      <label v-if="allowedParams.includes('tag_audio_events')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Tag audio events</span>
        <div class="w-full min-w-0 flex-1">
          <label class="flex items-center gap-2 text-sm text-text-muted">
            <input v-model="tagAudioEvents" type="checkbox" class="accent-primary" />
            Label non-speech sounds as [laughter], [applause], ...
          </label>
        </div>
      </label>

      <label v-if="allowedParams.includes('diarize')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Speaker labels</span>
        <div class="w-full min-w-0 flex-1">
          <label class="flex items-center gap-2 text-sm text-text-muted">
            <input v-model="diarize" type="checkbox" class="accent-primary" />
            Detect speakers automatically (overrides speaker count)
          </label>
        </div>
      </label>

      <label v-if="allowedParams.includes('num_speakers')" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
        <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Speaker count</span>
        <div class="w-full min-w-0 flex-1">
          <input
            v-model="numSpeakers"
            type="number"
            step="1"
            min="1"
            max="32"
            :disabled="diarize"
            placeholder="auto-detect"
            class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary disabled:opacity-50"
          />
        </div>
      </label>

      <div class="mt-1">
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between mb-1.5">
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Request</span>
          <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
            <button
              type="button"
              class="inline-flex items-center gap-1 text-xs text-text-muted hover:text-primary transition-colors"
              @click="copyCurl('curl', curlSnippet)"
            >
              <span class="material-symbols-outlined text-[14px]">{{ copiedCurl === 'curl' ? 'check' : 'content_copy' }}</span>
              {{ copiedCurl === 'curl' ? 'Copied' : 'Copy' }}
            </button>
            <!-- ponytail: tombol Run memanggil gateway nyata POST /v1/audio/transcriptions dengan FormData. -->
            <button
              type="button"
              :disabled="running || !audioFile"
              class="flex w-full sm:w-auto items-center justify-center gap-1.5 px-3 py-1 rounded-lg bg-[#e56a4a] text-white text-xs font-medium hover:bg-[#c24a2f] transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
              @click="handleRun"
            >
              <span class="material-symbols-outlined text-[14px]">play_arrow</span>
              Run
            </button>
          </div>
        </div>
        <pre class="bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all">{{ curlSnippet }}</pre>
      </div>

      <p v-if="error" class="text-xs text-red-500 break-words">{{ error }}</p>
      <pre v-if="result" class="text-xs font-mono bg-sidebar rounded-lg px-3 py-2.5 overflow-x-auto whitespace-pre-wrap break-all">{{ JSON.stringify(result.data, null, 2) }}\n\n⚡ {{ result.latencyMs }}ms</pre>

      <div>
        <div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between mb-1.5">
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Response</span>
        </div>
        <pre class="bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all opacity-70">{{ resultStr }}</pre>
      </div>
    </div>
  </Card>
  </div>
</template>
