<!-- ponytail: port visual 1:1 dari 9router media-providers/[kind]/[id]/components/TtsExampleCard.js. Run memanggil gateway nyata POST /v1/audio/speech (tanpa prefix /api) dengan respons blob/audio dan header Authorization dari input API key bila diisi; Copy menyalin teks curl lokal (kunci hanya ditampilkan ter-mask, tunnel hanya untuk cuplikan); konfigurasi/model/suara dan daftar bahasa modal tetap fallback lokal karena backend tidak punya route katalog media-providers untuk data itu (route suara yang ada adalah /v1/audio/voices tetapi bentuk responsnya belum diverifikasi terhadap modal ini, jadi daftar lokal dipertahankan tanpa mengarang endpoint). Panel Response contoh tetap teks lokal. Row dari exampleShared.js dirender inline setara. Modal shared terport dipakai. -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Modal from "@/shared/components/Modal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const props = defineProps({
  providerId: { type: String, required: true },
});

// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk alias TTS.
const previewAliases = {
  openai: "openai",
  openrouter: "openrouter",
  elevenlabs: "el",
  "edge-tts": "edge-tts",
  "google-tts": "google-tts",
  "local-device": "local-device",
  xai: "xai",
  nvidia: "nvidia",
  hyperbolic: "hyperbolic",
  deepgram: "deepgram",
  huggingface: "huggingface",
  cartesia: "cartesia",
  playht: "playht",
  coqui: "coqui",
  tortoise: "tortoise",
  inworld: "inworld",
  qwen: "qwen",
  "selfhosted-tts": "selfhosted-tts",
  "ollama-local": "ollama-local",
};
// ponytail: fallback lokal untuk cuplikan curl; fetch Run selalu ke gateway /v1 same-origin.
const previewEndpoint = "http://localhost:3000";
// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk konfigurasi TTS.
const previewTtsConfig = {
  "edge-tts": { hasBrowseButton: true, voiceSource: "api-language" },
  "google-tts": { hasBrowseButton: true, voiceSource: "hardcoded" },
  openai: { hasModelSelector: true, hasBrowseButton: false, voiceSource: "hardcoded" },
  openrouter: { hasModelSelector: true, hasBrowseButton: false, voiceSource: "hardcoded" },
  elevenlabs: { hasModelSelector: true, hasBrowseButton: true, hasVoiceIdInput: true, voiceSource: "api-language" },
  "local-device": { hasBrowseButton: true, voiceSource: "api-language" },
  "selfhosted-tts": { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "manual" },
  "ollama-local": { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "hardcoded", defaultVoiceId: "default", defaultFormat: "wav", formatOptions: [{ value: "wav", label: "WAV (Binary)" }, { value: "pcm", label: "PCM (Raw)" }] },
  xai: { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "config", defaultVoiceId: "eve", formatOptions: [{ value: "mp3", label: "MP3 (Binary)" }, { value: "wav", label: "WAV (Binary)" }, { value: "pcm", label: "PCM (Raw)" }] },
  nvidia: { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "config" },
  hyperbolic: { hasModelSelector: true, voiceSource: "config" },
  deepgram: { hasBrowseButton: true, voiceSource: "api-language" },
  huggingface: { hasModelSelector: true, voiceSource: "config" },
  cartesia: { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "config" },
  playht: { hasModelSelector: true, hasVoiceIdInput: true, voiceSource: "config" },
  coqui: { hasModelSelector: true, voiceSource: "config" },
  tortoise: { hasModelSelector: true, voiceSource: "config" },
  inworld: { hasModelSelector: true, voiceSource: "config" },
  qwen: { hasModelSelector: true, voiceSource: "config" },
};
// ponytail: fallback lokal; backend tidak punya route katalog media-providers untuk model TTS.
const previewTtsModels = {
  openai: [{ id: "tts-1", name: "TTS-1" }, { id: "gpt-4o-mini-tts", name: "GPT-4o Mini TTS" }],
  openrouter: [{ id: "openai/gpt-4o-mini-tts", name: "GPT-4o Mini TTS" }],
  "ollama-local": [{ id: "phonon:multilingual", name: "Phonon Multilingual" }],
  xai: [{ id: "grok-tts", name: "Grok TTS" }],
  nvidia: [{ id: "nvidia/tts", name: "NVIDIA TTS" }],
};
// ponytail: fallback lokal untuk suara awal; daftar bahasa modal di bawah tetap lokal sampai bentuk /v1/audio/voices terverifikasi.
const previewTtsVoices = {
  openai: [{ id: "alloy", name: "Alloy" }, { id: "echo", name: "Echo" }, { id: "fable", name: "Fable" }],
  "ollama-local": [{ id: "default", name: "Default" }],
  xai: [{ id: "eve", name: "Eve" }, { id: "ara", name: "Ara" }],
};
// ponytail: fallback lokal untuk modal bahasa; pertahankan sampai bentuk respons /v1/audio/voices terverifikasi terhadap modal ini.
const previewLanguages = [
  { code: "en", name: "English", voices: [{ id: "en-US-AriaNeural", name: "Aria" }, { id: "en-US-GuyNeural", name: "Guy" }] },
  { code: "id", name: "Indonesian", voices: [{ id: "id-ID-ArdiNeural", name: "Ardi" }] },
  { code: "ja", name: "Japanese", voices: [{ id: "ja-JP-NanamiNeural", name: "Nanami" }] },
];
const previewKey = "";
const previewConnectionCount = 0;
const DEFAULT_TTS_RESPONSE_EXAMPLE = `// Audio will appear here after running.
// Example JSON response (response_format=json):
{
  "format": "mp3",
  "audio": "//NExAANaAIIAUAAANNNNNNNN..." // base64 encoded MP3
}`;

const providerAlias = computed(() => previewAliases[props.providerId] || props.providerId);
const config = computed(() => previewTtsConfig[props.providerId] || previewTtsConfig["edge-tts"]);
const formatOptions = computed(
  () =>
    config.value.formatOptions || [
      { value: "mp3", label: "MP3 (Binary)" },
      { value: "json", label: "JSON (Base64)" },
    ],
);

const selectedVoice = ref(config.value.defaultVoiceId || "");
const selectedVoiceName = ref("");
const voiceId = ref(config.value.defaultVoiceId || "");
const countryVoices = ref([]);
const selectedLang = ref("");
const selectedModel = ref("");
const input = ref("Hello, this is a text to speech test.");
const style = ref("");
const apiKey = ref(previewKey);
const useTunnel = ref(false);
const localEndpoint = ref(previewEndpoint);
const tunnelEndpoint = ref("");
const responseFormat = ref(config.value.defaultFormat || config.value.formatOptions?.[0]?.value || "mp3");
const error = ref("");
const languageHint = ref("");
const connectionCount = ref(previewConnectionCount);
const { copied: copiedCurl, copy: copyCurl } = useCopyToClipboard();

const modalOpen = ref(false);
const modalSearch = ref("");
const languages = ref(previewLanguages);
const byLang = computed(() => Object.fromEntries(languages.value.map((l) => [l.code, l])));

const ttsModels = computed(() => previewTtsModels[props.providerId] || []);
const initialVoices = computed(() => previewTtsVoices[props.providerId] || []);

if (ttsModels.value.length && !selectedModel.value) selectedModel.value = ttsModels.value[0].id;
if (initialVoices.value.length && !countryVoices.value.length) {
  countryVoices.value = initialVoices.value;
  if (!selectedVoice.value) {
    selectedVoice.value = initialVoices.value[0].id;
    selectedVoiceName.value = initialVoices.value[0].name || initialVoices.value[0].id;
    if (config.value.hasVoiceIdInput) voiceId.value = initialVoices.value[0].id;
  }
}

const endpoint = computed(() => (useTunnel.value ? tunnelEndpoint.value : localEndpoint.value));
const activeVoiceId = computed(() => (config.value.hasVoiceIdInput ? voiceId.value || selectedVoice.value : selectedVoice.value));
const modelFull = computed(() => {
  if (props.providerId === "selfhosted-tts") {
    const model = selectedModel.value.trim();
    const voice = activeVoiceId.value.trim();
    return model ? `${providerAlias.value}/${model}${voice ? `/${voice}` : ""}` : "";
  }
  if (props.providerId === "ollama-local") {
    const model = (selectedModel.value || "phonon:multilingual").trim();
    const voice = activeVoiceId.value.trim();
    return `${providerAlias.value}/${model}${voice && voice !== "default" ? `/${voice}` : ""}`;
  }
  if (config.value.hasModelSelector && selectedModel.value && activeVoiceId.value)
    return `${providerAlias.value}/${selectedModel.value}/${activeVoiceId.value}`;
  if (config.value.hasModelSelector && selectedModel.value) return `${providerAlias.value}/${selectedModel.value}`;
  if (activeVoiceId.value) return `${providerAlias.value}/${activeVoiceId.value}`;
  return "";
});
const ttsBody = computed(() => {
  const b = { model: modelFull.value, input: input.value };
  if (config.value.hasLanguageHint && languageHint.value) b.language = languageHint.value;
  if (config.value.hasStyleInput && style.value.trim()) b.style = style.value.trim();
  if (responseFormat.value && responseFormat.value !== "json" && responseFormat.value !== "mp3") b.response_format = responseFormat.value;
  return b;
});
const outputExt = computed(() =>
  responseFormat.value === "pcm" ? "pcm" : responseFormat.value === "wav" || props.providerId === "ollama-local" ? "wav" : "mp3",
);
const curlSnippet = computed(
  () =>
    `curl -X POST ${endpoint.value}/v1/audio/speech${responseFormat.value === "json" ? "?response_format=json" : ""} \\\n  -H "Content-Type: application/json" \\\n  -H "Authorization: Bearer ${apiKey.value || "YOUR_KEY"}" \\\n  -d '${JSON.stringify(ttsBody.value)}' \\\n  ${responseFormat.value === "json" ? "" : `--output speech.${outputExt.value}`}`,
);
const maskedKey = computed(() =>
  apiKey.value ? `${apiKey.value.slice(0, 8)}${"•".repeat(Math.min(20, Math.max(0, apiKey.value.length - 8)))}` : "",
);

const filteredLanguages = computed(() =>
  modalSearch.value
    ? languages.value.filter(
        (c) => c.name.toLowerCase().includes(modalSearch.value.toLowerCase()) || c.code.toLowerCase().includes(modalSearch.value.toLowerCase()),
      )
    : languages.value,
);
const selectedLangName = computed(
  () => languages.value.find((l) => l.code === selectedLang.value)?.name || selectedLang.value,
);

// ponytail: modal bahasa memakai daftar lokal previewLanguages (fallback; lihat komentar header soal /v1/audio/voices).
function openModal() {
  modalOpen.value = true;
  modalSearch.value = "";
}
function handlePickLanguage(lang) {
  modalOpen.value = false;
  selectedLang.value = lang.code;
  const voices = byLang.value[lang.code]?.voices || [];
  countryVoices.value = voices;
  if (voices.length) {
    selectedVoice.value = voices[0].id;
    selectedVoiceName.value = voices[0].name;
    if (config.value.hasVoiceIdInput) voiceId.value = voices[0].id;
  }
}
function pickVoice(v) {
  selectedVoice.value = v.id;
  selectedVoiceName.value = v.name;
  if (config.value.hasVoiceIdInput) voiceId.value = v.id;
}
const running = ref(false);
const audioUrl = ref("");
const downloadUrl = ref("");
const jsonResponse = ref(null);
const latency = ref(null);
async function handleRun() {
  if (!input.value.trim() || !modelFull.value || running.value) return;
  running.value = true; error.value = ""; audioUrl.value = ""; downloadUrl.value = ""; jsonResponse.value = null;
  const start = Date.now();
  try {
    const headers = { "Content-Type": "application/json" };
    if (apiKey.value) headers["Authorization"] = `Bearer ${apiKey.value}`;
    const url = `/v1/audio/speech${responseFormat.value === "json" ? "?response_format=json" : ""}`;
    const res = await fetch(url, { method: "POST", credentials: "same-origin", headers, body: JSON.stringify({ ...ttsBody.value, input: input.value.trim() }) });
    latency.value = Date.now() - start;
    if (!res.ok) { const d = await res.json().catch(() => ({})); error.value = d?.error?.message || d?.error || `HTTP ${res.status}`; return; }
    if (responseFormat.value === "json") { jsonResponse.value = await res.json().catch(() => ({})); return; }
    const blob = await res.blob();
    const blobUrl = URL.createObjectURL(blob);
    audioUrl.value = blobUrl;
    downloadUrl.value = blobUrl;
  } catch (err) { error.value = err?.message || "Network error"; }
  finally { running.value = false; }
}
</script>

<template>
  <div>
    <Card>
      <h2 class="text-lg font-semibold mb-4">Example</h2>
      <div class="flex flex-col gap-2.5">
        <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Endpoint</span>
          <div class="w-full min-w-0 flex-1">
            <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
              <span class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm font-mono text-text-main bg-sidebar rounded-lg truncate">{{ endpoint }}/v1/audio/speech</span>
              <button
                v-if="tunnelEndpoint"
                type="button"
                :title="useTunnel ? 'Using tunnel' : 'Using local'"
                :class="useTunnel ? 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-primary/40 bg-primary/10 text-primary' : 'flex items-center gap-1 text-xs px-2 py-1.5 rounded-lg border shrink-0 transition-colors border-border text-text-muted hover:text-primary'"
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
              <span v-else-if="connectionCount > 0" class="text-text-muted italic">Using stored key(s) · {{ connectionCount }} connection{{ connectionCount > 1 ? 's' : '' }}</span>
              <span v-else class="text-text-muted italic">No key configured</span>
            </span>
          </div>
        </label>

        <label v-if="providerId === 'selfhosted-tts'" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
          <div class="w-full min-w-0 flex-1">
            <input
              v-model="selectedModel"
              placeholder="e.g. kokoro or Qwen3-TTS-12Hz-1.7B-CustomVoice-bf16"
              class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
            />
          </div>
        </label>
        <label
          v-else-if="config.hasModelSelector && (config.modelKey || ttsModels.length > 0)"
          class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3"
        >
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Model</span>
          <div class="w-full min-w-0 flex-1">
            <select
              v-model="selectedModel"
              class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            >
              <option v-for="m in ttsModels" :key="m.id" :value="m.id">{{ m.name || m.id }}</option>
            </select>
          </div>
        </label>

        <label v-if="config.hasLanguageHint" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Language</span>
          <div class="w-full min-w-0 flex-1">
            <select
              v-model="languageHint"
              class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            >
              <option value="">Auto-detect</option>
              <option v-for="l in config.languageOptions || []" :key="typeof l === 'string' ? l : l.id" :value="typeof l === 'string' ? l : l.name">
                {{ typeof l === 'string' ? l : l.name }}
              </option>
            </select>
          </div>
        </label>

        <label v-if="config.hasBrowseButton" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Language</span>
          <div class="w-full min-w-0 flex-1">
            <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
              <button
                type="button"
                class="w-full min-w-0 flex-1 px-3 py-1.5 text-sm border border-border rounded-lg bg-background font-mono truncate text-left hover:border-primary/40 transition-colors"
                @click="openModal"
              >
                <span v-if="selectedLang" class="text-text-main">{{ selectedLangName }}</span>
                <span v-else class="text-text-muted">No language selected</span>
              </button>
              <button
                type="button"
                class="flex w-full items-center justify-center gap-1 text-xs px-2.5 py-1.5 rounded-lg border border-border text-text-muted hover:text-primary hover:border-primary/40 transition-colors sm:w-auto sm:shrink-0"
                @click="openModal"
              >
                <span class="material-symbols-outlined text-[14px]">language</span>
                Select language
              </button>
            </div>
          </div>
        </label>

        <label v-if="countryVoices.length > 0" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Voice</span>
          <div class="w-full min-w-0 flex-1">
            <div class="flex flex-wrap gap-1.5">
              <button
                v-for="v in countryVoices"
                :key="v.id"
                type="button"
                :class="selectedVoice === v.id ? 'px-2.5 py-1 rounded-full text-xs border transition-colors bg-primary/15 border-primary/40 text-primary font-medium' : 'px-2.5 py-1 rounded-full text-xs border transition-colors border-border text-text-muted hover:text-primary hover:border-primary/40'"
                @click="pickVoice(v)"
              >
                {{ v.name }}<template v-if="v.language"> · {{ v.language }}</template><template v-if="v.gender"> · {{ String(v.gender)[0].toUpperCase() }}</template><span
                  v-if="v.free_users_allowed === true"
                  class="ml-1.5 px-1 py-0.5 text-[9px] font-semibold rounded bg-green-500/15 text-green-700 border border-green-500/20"
                  >Free</span
                ><span
                  v-if="v.free_users_allowed === false"
                  class="ml-1.5 px-1 py-0.5 text-[9px] font-semibold rounded bg-amber-500/15 text-amber-700 border border-amber-500/20"
                  >Paid</span
                >
              </button>
            </div>
          </div>
        </label>

        <label v-if="config.hasVoiceIdInput" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Voice ID</span>
          <div class="w-full min-w-0 flex-1">
            <div class="flex flex-col gap-1">
              <div class="relative">
                <input
                  v-model="voiceId"
                  :placeholder="providerId === 'selfhosted-tts' || providerId === 'ollama-local' ? 'e.g. Zoey, Easton, Freya, or default' : 'e.g. CwhRBWXzGAHq8TQ4Fs17'"
                  class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary font-mono"
                  @input="selectedVoice = voiceId"
                />
                <button
                  v-if="voiceId"
                  type="button"
                  class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
                  @click="voiceId = ''; selectedVoice = ''"
                >
                  <span class="material-symbols-outlined text-[14px]">close</span>
                </button>
              </div>
            </div>
          </div>
        </label>

        <label v-if="config.hasLanguageDropdown" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Language</span>
          <div class="w-full min-w-0 flex-1">
            <select
              v-model="selectedVoice"
              class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            >
              <option v-for="m in ttsModels" :key="m.id" :value="m.id">{{ m.name || m.id }}</option>
            </select>
          </div>
        </label>

        <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Input</span>
          <div class="w-full min-w-0 flex-1">
            <div class="relative">
              <input
                v-model="input"
                class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
              />
              <button
                v-if="input"
                type="button"
                class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
                @click="input = ''"
              >
                <span class="material-symbols-outlined text-[14px]">close</span>
              </button>
            </div>
          </div>
        </label>

        <label v-if="config.hasStyleInput" class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Style</span>
          <div class="w-full min-w-0 flex-1">
            <div class="relative">
              <textarea
                v-model="style"
                rows="2"
                placeholder="e.g. a warm, gentle voice, speaking slowly with a British accent"
                class="w-full px-3 py-1.5 pr-7 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary resize-none"
              />
              <button
                v-if="style"
                type="button"
                class="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-primary transition-colors"
                @click="style = ''"
              >
                <span class="material-symbols-outlined text-[14px]">close</span>
              </button>
            </div>
          </div>
        </label>

        <label class="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-center sm:gap-3">
          <span class="w-full text-xs font-medium text-text-muted sm:w-20 sm:shrink-0">Output Format</span>
          <div class="w-full min-w-0 flex-1">
            <select
              v-model="responseFormat"
              class="w-full px-3 py-1.5 text-sm border border-border rounded-lg bg-background focus:outline-none focus:border-primary"
            >
              <option v-for="opt in formatOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
            </select>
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
              <!-- ponytail: tombol Run memanggil gateway nyata POST /v1/audio/speech (blob/audio + Authorization dari input bila diisi). -->
              <button
                type="button"
                :disabled="running"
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
        <audio v-if="audioUrl" :src="audioUrl" controls class="w-full" />
        <a v-if="downloadUrl" :href="downloadUrl" download="speech.mp3" class="text-xs text-primary hover:underline">Download audio</a>
        <span v-if="latency != null" class="text-[11px] text-text-muted">⚡ {{ latency }}ms</span>
        <pre v-if="jsonResponse" class="text-xs font-mono bg-sidebar rounded-lg px-3 py-2.5 overflow-x-auto whitespace-pre-wrap break-all">{{ JSON.stringify(jsonResponse, null, 2) }}</pre>

        <div>
          <span class="text-xs font-semibold text-text-muted uppercase tracking-wider">Response</span>
          <pre class="mt-1.5 bg-sidebar rounded-lg px-3 py-2.5 text-xs font-mono text-text-main overflow-x-auto whitespace-pre-wrap break-all opacity-50">{{ DEFAULT_TTS_RESPONSE_EXAMPLE }}</pre>
        </div>
      </div>
    </Card>

    <Modal :is-open="modalOpen" title="Select Language" size="md" @close="modalOpen = false">
      <div class="flex flex-col gap-3">
        <input
          v-model="modalSearch"
          placeholder="Search language..."
          aria-label="Search language"
          class="w-full px-3 py-2 text-sm border border-border rounded-[12px] lg-inset focus:outline-none focus:border-primary"
        />
        <div class="max-h-[50vh] overflow-y-auto">
          <div class="flex flex-col gap-0.5">
            <button
              v-for="c in filteredLanguages"
              :key="c.code"
              type="button"
              :aria-pressed="selectedLang === c.code"
              :class="selectedLang === c.code ? 'flex items-center justify-between w-full px-3 py-2 rounded-[10px] text-left hover:bg-surface-2 transition-colors bg-primary/10 text-primary' : 'flex items-center justify-between w-full px-3 py-2 rounded-[10px] text-left hover:bg-surface-2 transition-colors'"
              @click="handlePickLanguage(c)"
            >
              <span class="text-sm">{{ c.name }}</span>
              <div class="flex items-center gap-2 shrink-0">
                <span class="text-xs text-text-muted">{{ c.voices.length }} voices</span>
                <span v-if="selectedLang === c.code" aria-hidden="true" class="material-symbols-outlined text-[16px] text-primary">check</span>
              </div>
            </button>
            <p v-if="filteredLanguages.length === 0" class="text-xs text-text-muted px-2 py-3">No languages found.</p>
          </div>
        </div>
      </div>
    </Modal>
  </div>
</template>
