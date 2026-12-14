<!-- ponytail: port visual 1:1 dari 9router basic-chat/BasicChatPageClient.js. Kirim pesan asal selalu POST streaming ke /api/dashboard/chat/completions — di slice statis tombol kirim dibuat disabled (tidak memanggil API apa pun, tidak menampilkan respons model palsu). Composer/draft/attach lokal boleh diketik; model & history dari konstanta lokal previewProviders/previewSessions (asal: localStorage + /api/providers). Attach gambar lokal (FileReader, tanpa jaringan) dipertahankan. Enter-to-send dibuat no-op karena send non-operasional. Banner loadError, tombol Stop, dan kursor streaming asal dirender sebagai kondisi inert (selalu false/kosong di slice statis). -->
<script setup>
import { computed, onMounted, onUnmounted, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProviders = [
  {
    providerId: "anthropic",
    providerName: "Anthropic",
    models: [
      { id: "cc/claude-sonnet-4-5", requestModel: "anthropic/claude-sonnet-4-5", name: "claude-sonnet-4-5" },
      { id: "cc/claude-opus-4-5", requestModel: "anthropic/claude-opus-4-5", name: "claude-opus-4-5" },
      { id: "cc/claude-haiku-4-5", requestModel: "anthropic/claude-haiku-4-5", name: "claude-haiku-4-5" },
    ],
  },
  {
    providerId: "openai",
    providerName: "OpenAI (Codex)",
    models: [
      { id: "cx/gpt-5", requestModel: "openai/gpt-5", name: "gpt-5" },
      { id: "cx/gpt-5-mini", requestModel: "openai/gpt-5-mini", name: "gpt-5-mini" },
    ],
  },
  {
    providerId: "gemini",
    providerName: "Gemini",
    models: [
      { id: "gm/gemini-2.5-pro", requestModel: "gemini/gemini-2.5-pro", name: "gemini-2.5-pro" },
      { id: "gm/gemini-2.5-flash", requestModel: "gemini/gemini-2.5-flash", name: "gemini-2.5-flash" },
    ],
  },
  {
    providerId: "opencode",
    providerName: "OpenCode Zen",
    models: [
      { id: "oc/mimo-v2.6-flash-free", requestModel: "opencode/mimo-v2.6-flash-free", name: "mimo-v2.6-flash-free" },
    ],
  },
];
const previewSessions = [
  {
    id: "session-preview-1",
    title: "New chat",
    providerId: "anthropic",
    providerName: "Anthropic",
    modelId: "cc/claude-sonnet-4-5",
    modelName: "claude-sonnet-4-5",
    createdAt: "2026-12-14T00:00:00.000Z",
    updatedAt: "2026-12-14T00:00:00.000Z",
    messages: [],
  },
];

const sessions = ref(previewSessions.map((s) => ({ ...s, messages: [...s.messages] })));
const activeSessionId = ref(previewSessions[0].id);
const activeProviderId = ref("anthropic");
const activeModelId = ref("cc/claude-sonnet-4-5");
const draft = ref("");
const attachments = ref([]);
const modelMenuOpen = ref(false);
const historyOpen = ref(false);
const fileInputRef = ref(null);
const modelMenuRef = ref(null);
const historyMenuRef = ref(null);
// ponytail: state loading/streaming/error asal — selalu inert di slice statis (tanpa pemanggilan API/stream).
const loadingData = ref(false);
const isSending = ref(false);
const loadError = ref("");

function createId() {
  if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID();
  return `chat_${Date.now()}_${Math.random().toString(16).slice(2)}`;
}

const modelIndex = computed(() => {
  const map = new Map();
  for (const group of previewProviders) {
    for (const model of group.models) {
      map.set(model.id, { ...model, providerId: group.providerId, providerName: group.providerName });
    }
  }
  return map;
});

const activeProviderGroup = computed(
  () => previewProviders.find((g) => g.providerId === activeProviderId.value) || previewProviders[0] || null,
);

const activeModel = computed(() => {
  if (activeModelId.value && modelIndex.value.has(activeModelId.value)) return modelIndex.value.get(activeModelId.value);
  if (activeSessionId.value) {
    const session = sessions.value.find((s) => s.id === activeSessionId.value);
    if (session?.modelId && modelIndex.value.has(session.modelId)) return modelIndex.value.get(session.modelId);
  }
  return activeProviderGroup.value?.models?.[0] || null;
});

const currentSession = computed(() => sessions.value.find((s) => s.id === activeSessionId.value) || null);
const currentMessages = computed(() => currentSession.value?.messages || []);
const sessionItems = computed(() => [...sessions.value].sort((a, b) => new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime()));
// ponytail: send non-operasional di slice statis — selalu disabled, tidak ada respons palsu.
const canSend = computed(() => false);
const modelLabel = computed(() => (activeModel.value ? `${activeModel.value.name}` : "Select model"));
const modelSubLabel = computed(() => (activeModel.value ? activeModel.value.requestModel : "Choose from connected providers"));

function formatRelativeTime(value) {
  if (!value) return "Now";
  const time = new Date(value).getTime();
  if (Number.isNaN(time)) return "Now";
  const diffMinutes = Math.max(1, Math.round((Date.now() - time) / 60000));
  if (diffMinutes < 60) return `${diffMinutes}m`;
  const diffHours = Math.round(diffMinutes / 60);
  if (diffHours < 24) return `${diffHours}h`;
  return `${Math.round(diffHours / 24)}d`;
}

function ensureSessionForModel(model) {
  if (!model) return null;
  return {
    id: createId(),
    title: "New chat",
    providerId: model.providerId,
    providerName: model.providerName,
    modelId: model.id,
    modelName: model.name,
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    messages: [],
  };
}

function handleNewChat() {
  if (!activeModel.value) return;
  const session = ensureSessionForModel(activeModel.value);
  sessions.value = [session, ...sessions.value];
  activeSessionId.value = session.id;
  activeProviderId.value = session.providerId;
  activeModelId.value = session.modelId;
  draft.value = "";
  attachments.value = [];
}

function handleSelectSession(sessionId) {
  const session = sessions.value.find((s) => s.id === sessionId);
  if (!session) return;
  activeSessionId.value = sessionId;
  activeProviderId.value = session.providerId || activeProviderId.value;
  activeModelId.value = session.modelId || activeModelId.value;
  historyOpen.value = false;
}

function handleDeleteCurrentChat() {
  if (!activeSessionId.value) return;
  const nextSessions = sessions.value.filter((s) => s.id !== activeSessionId.value);
  const fallback = nextSessions[0] || null;
  sessions.value = nextSessions;
  if (fallback) {
    activeSessionId.value = fallback.id;
    activeProviderId.value = fallback.providerId;
    activeModelId.value = fallback.modelId;
  } else {
    activeSessionId.value = "";
    activeProviderId.value = "";
    activeModelId.value = "";
  }
}

function handleSelectModel(modelId) {
  const model = modelIndex.value.get(modelId);
  if (!model) return;
  const current = sessions.value.find((s) => s.id === activeSessionId.value);
  if (current && current.messages.length > 0) {
    const session = ensureSessionForModel(model);
    sessions.value = [session, ...sessions.value];
    activeSessionId.value = session.id;
  } else if (current) {
    sessions.value = sessions.value.map((item) =>
      item.id === current.id
        ? { ...item, providerId: model.providerId, providerName: model.providerName, modelId: model.id, modelName: model.name }
        : item,
    );
    activeSessionId.value = current.id;
  } else {
    const session = ensureSessionForModel(model);
    sessions.value = [session, ...sessions.value];
    activeSessionId.value = session.id;
  }
  activeProviderId.value = model.providerId;
  activeModelId.value = model.id;
  modelMenuOpen.value = false;
}

async function handleAttachFiles(event) {
  const files = Array.from(event.target.files || []);
  if (files.length === 0) return;
  const images = files.filter((file) => file.type.startsWith("image/"));
  if (images.length === 0) {
    event.target.value = "";
    return;
  }
  const converted = await Promise.all(
    images.map(
      async (file) =>
        new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () =>
            resolve({ id: createId(), name: file.name, type: file.type, size: file.size, dataUrl: String(reader.result || "") });
          reader.onerror = () => reject(reader.error || new Error("Failed to read file"));
          reader.readAsDataURL(file);
        }),
    ),
  );
  attachments.value = [...attachments.value, ...converted];
  event.target.value = "";
}

function removeAttachment(attachmentId) {
  attachments.value = attachments.value.filter((a) => a.id !== attachmentId);
}

function textValue(value) {
  if (typeof value === "string") return value;
  if (value == null) return "";
  if (Array.isArray(value)) return value.map(textValue).filter(Boolean).join(" ");
  if (typeof value === "object") {
    if (typeof value.message === "string") return value.message;
    if (typeof value.error === "string") return value.error;
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

function getLatestText(session) {
  const latest = [...(session.messages || [])].reverse().find((m) => m.role === "user") || session.messages?.[0];
  return textValue(latest?.content) || "Empty chat";
}

// ponytail: send asal POST streaming ke API — dibuat no-op/disabled di slice statis; jangan tampilkan respons model palsu.
function noopSend() {}

// ponytail: stop asal abort stream — no-op di slice statis (isSending selalu false).
function noopStop() {}

function handleKeyDown(event) {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    // ponytail: Enter-to-send non-operasional (send disabled di slice statis).
  }
}

function handleClickOutside(event) {
  if (modelMenuRef.value && !modelMenuRef.value.contains(event.target)) {
    modelMenuOpen.value = false;
  }
  if (historyMenuRef.value && !historyMenuRef.value.contains(event.target)) {
    historyOpen.value = false;
  }
}
onMounted(() => document.addEventListener("mousedown", handleClickOutside));
onUnmounted(() => document.removeEventListener("mousedown", handleClickOutside));
</script>

<template>
  <div class="relative flex-1 flex flex-col h-full min-h-0 min-w-0 bg-bg text-text-main overflow-hidden">
    <div class="relative mx-auto flex flex-1 h-full min-h-0 w-full max-w-4xl flex-col">
      <div class="flex shrink-0 items-center justify-between gap-3 px-4 py-3 lg:px-6">
        <div ref="modelMenuRef" class="relative">
          <button
            type="button"
            :aria-expanded="modelMenuOpen"
            aria-haspopup="menu"
            aria-controls="chat-model-menu"
            class="flex items-center gap-3 rounded-2xl border border-border bg-surface-2 px-4 py-3 text-left transition hover:bg-surface-3"
            @click="modelMenuOpen = !modelMenuOpen"
          >
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="text-sm font-semibold text-text-main">{{ modelLabel }}</span>
                <span class="material-symbols-outlined text-[18px] text-text-muted">expand_more</span>
              </div>
              <p class="truncate text-xs text-text-muted">{{ modelSubLabel }}</p>
            </div>
          </button>

          <div v-if="modelMenuOpen" id="chat-model-menu" role="menu" class="absolute left-0 top-[calc(100%+10px)] z-30 w-[min(520px,calc(100vw-2rem))] overflow-hidden rounded-[20px] border border-border bg-surface shadow-[var(--lg-shadow)]">
            <div class="border-b border-border px-4 py-3">
              <p class="text-xs uppercase tracking-[0.22em] text-text-muted">Models</p>
              <p class="text-sm text-text-muted">Only from connected providers</p>
            </div>
            <div class="max-h-[60vh] overflow-y-auto p-2 custom-scrollbar">
              <div v-for="group in previewProviders" :key="group.providerId" class="mb-2 rounded-[16px] border border-border bg-surface-2 p-2">
                <div class="flex items-center justify-between px-2 py-2">
                  <p class="text-sm font-semibold text-text-main">{{ group.providerName }}</p>
                  <Badge size="sm" variant="default">{{ group.models.length }}</Badge>
                </div>
                <div class="grid gap-2 sm:grid-cols-2">
                  <button
                    v-for="model in group.models"
                    :key="model.id"
                    type="button"
                    :class="`rounded-[14px] border px-3 py-3 text-left transition ${model.id === activeModelId ? 'border-primary/40 bg-primary/10' : 'border-border bg-surface-2 hover:bg-surface-2'}`"
                    @click="handleSelectModel(model.id)"
                  >
                    <div class="flex items-start justify-between gap-3">
                      <div class="min-w-0">
                        <p class="truncate text-sm font-medium text-text-main">{{ model.name }}</p>
                        <p class="truncate text-[11px] text-text-muted">{{ model.requestModel }}</p>
                      </div>
                      <span v-if="model.id === activeModelId" class="material-symbols-outlined text-[18px] text-blue-300">check_circle</span>
                    </div>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            :aria-expanded="historyOpen"
            aria-haspopup="dialog"
            aria-controls="chat-history-menu"
            class="rounded-2xl border border-border bg-surface-2 px-4 py-3 text-sm text-text-main transition hover:bg-surface-3"
            @click="historyOpen = !historyOpen"
          >
            History
          </button>
          <Button variant="ghost" size="sm" icon="delete" :disabled="!activeSessionId || sessions.length === 0" @click="handleDeleteCurrentChat">
            Clear
          </Button>
        </div>
      </div>

      <div v-if="historyOpen" id="chat-history-menu" ref="historyMenuRef" role="dialog" aria-label="Recent chats" class="absolute right-4 top-[72px] z-20 w-[min(360px,calc(100vw-2rem))] rounded-[20px] border border-border bg-surface p-2 shadow-[var(--lg-shadow)] lg:right-6">
        <div class="px-3 py-2">
          <p class="text-xs uppercase tracking-[0.22em] text-text-muted">Recent chats</p>
        </div>
        <div class="max-h-[48vh] space-y-2 overflow-y-auto p-1 custom-scrollbar">
          <div v-if="sessionItems.length === 0" class="rounded-[16px] border border-dashed border-border bg-surface-2 p-4 text-sm text-text-muted">
            No conversations yet.
          </div>
          <template v-else>
            <button
              v-for="session in sessionItems"
              :key="session.id"
            type="button"
            :class="`w-full rounded-[16px] border px-3 py-3 text-left transition ${session.id === activeSessionId ? 'border-primary/40 bg-primary/10' : 'border-border bg-surface-2 hover:bg-surface-2'}`"
            @click="handleSelectSession(session.id)"
          >
            <div class="flex items-start justify-between gap-3">
              <div class="min-w-0 flex-1">
                <p class="truncate text-sm font-medium text-text-main">{{ session.title }}</p>
                <p class="mt-1 truncate text-xs text-text-muted">{{ getLatestText(session) }}</p>
              </div>
              <span class="text-[10px] text-text-muted shrink-0">{{ formatRelativeTime(session.updatedAt) }}</span>
            </div>
            </button>
          </template>
        </div>
      </div>

      <div v-if="loadError" class="mt-4 rounded-[18px] border border-rose-500/20 bg-rose-500/10 px-4 py-3 text-rose-100">
        <div class="flex items-start gap-3">
          <span class="material-symbols-outlined text-[20px]">error</span>
          <p class="text-sm leading-6">{{ loadError }}</p>
        </div>
      </div>

      <div class="flex flex-1 flex-col min-h-0">
        <div class="flex-1 overflow-y-auto py-4 custom-scrollbar">
          <div v-if="currentMessages.length === 0" class="flex min-h-[50vh] items-center justify-center px-4 text-center">
            <div class="max-w-xl space-y-4">
              <div class="mx-auto flex size-16 items-center justify-center rounded-[20px] border border-border bg-surface-2 text-text-main">
                <span class="material-symbols-outlined text-[30px]">chat</span>
              </div>
              <div class="space-y-2">
                <h2 class="text-2xl font-semibold text-text-main">Start a conversation</h2>
                <p class="text-sm leading-6 text-text-main/60">
                  Simple chat interface to interact with any AI model from connected providers. Select a model and start chatting!
                </p>
              </div>
            </div>
          </div>

          <div class="mx-auto flex w-full max-w-3xl flex-col gap-4 px-4">
            <div v-for="message in currentMessages" :key="message.id" :class="`flex w-full ${message.role === 'user' ? 'justify-end' : 'justify-start'} mb-6`">
              <div :class="`max-w-[min(88%,42rem)] ${message.role === 'user' ? 'rounded-3xl bg-surface-2 px-5 py-3.5 text-text-main' : 'text-text-main'}`">
                <div class="mb-1 flex items-center justify-between gap-3">
                  <span class="text-xs font-semibold">{{ message.role === "user" ? "You" : activeModel?.name || "Assistant" }}</span>
                </div>
                <div v-if="message.attachments?.length" class="mb-3 grid grid-cols-2 gap-2 sm:grid-cols-3 mt-2">
                  <a v-for="attachment in message.attachments" :key="attachment.id" :href="attachment.dataUrl" target="_blank" rel="noreferrer" class="overflow-hidden rounded-[18px] border border-border bg-surface-2">
                    <img :src="attachment.dataUrl" :alt="attachment.name" class="h-28 w-full object-cover" loading="lazy" decoding="async" />
                  </a>
                </div>
                <div class="whitespace-pre-wrap break-words text-[15px] leading-7">{{ textValue(message.content) }}<span v-if="message.role === 'assistant' && message.status === 'streaming' && !textValue(message.content)" class="inline-block animate-pulse">▋</span></div>
              </div>
            </div>
          </div>
        </div>

        <div class="shrink-0 pt-2">
          <div v-if="attachments.length > 0" class="mx-auto mb-3 flex w-full max-w-3xl flex-wrap gap-2 px-4">
            <div v-for="attachment in attachments" :key="attachment.id" class="flex items-center gap-2 rounded-full border border-border bg-surface-2 px-3 py-2">
              <span class="text-xs text-text-main max-w-[12rem] truncate">{{ attachment.name }}</span>
              <button type="button" class="text-text-muted hover:text-text-main" aria-label="Remove attachment" @click="removeAttachment(attachment.id)">
                <span class="material-symbols-outlined text-[18px]">close</span>
              </button>
            </div>
          </div>

          <div class="mx-auto w-full max-w-3xl px-4 pb-2">
            <div class="rounded-[26px] bg-surface-2 px-3 pt-3 pb-2 shadow-[var(--lg-shadow)] ring-1 ring-border">
              <textarea
                v-model="draft"
                placeholder="Message AI"
                rows="1"
                class="w-full resize-none bg-transparent px-2 text-[15px] leading-6 text-text-main outline-none placeholder:text-text-muted custom-scrollbar max-h-[25vh] overflow-y-auto"
                @keydown="handleKeyDown"
              />

              <div class="mt-2 flex items-center justify-between gap-3">
                <div class="flex items-center gap-2">
                  <button type="button" aria-label="Attach files" :disabled="!activeModel || loadingData" class="p-2 text-text-muted hover:text-text-main transition rounded-full hover:bg-surface-2" @click="fileInputRef?.click()">
                    <span class="material-symbols-outlined text-[20px]">attach_file</span>
                  </button>
                  <input ref="fileInputRef" type="file" accept="image/*" multiple class="hidden" @change="handleAttachFiles" />
                  <span class="text-xs font-medium text-text-muted truncate max-w-[120px]">{{ activeModel ? activeModel.name : "No model" }}</span>
                </div>

                <div class="flex items-center gap-2">
                  <!-- ponytail: stop asal abort stream — hanya tampil saat isSending (selalu false di slice statis). -->
                  <button v-if="isSending" type="button" aria-label="Stop generating" disabled class="p-2 text-text-main bg-surface-2 hover:bg-surface-3 transition rounded-full h-8 w-8 flex items-center justify-center" @click="noopStop">
                    <span class="material-symbols-outlined text-[16px]">stop</span>
                  </button>
                  <!-- ponytail: kirim asal selalu memanggil API streaming — disabled/no-op di slice statis, tanpa respons palsu. -->
                  <button type="button" aria-label="Send message" disabled title="Kirim pesan belum tersedia di preview statis" class="h-8 w-8 rounded-full flex items-center justify-center transition bg-surface-2 text-text-muted cursor-not-allowed" @click="noopSend">
                    <span class="material-symbols-outlined text-[16px]">arrow_upward</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <p class="mx-auto mt-2 max-w-3xl px-4 pb-4 text-center text-[11px] text-text-muted">
          Model list is filtered from connected providers.
        </p>
      </div>
    </div>
  </div>
</template>
