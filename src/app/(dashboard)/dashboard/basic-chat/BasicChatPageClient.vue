<!-- ponytail: port visual 1:1 dari 9router basic-chat/BasicChatPageClient.js. Model dari GET /v1/models nyata (kosong bila gagal, error ditampilkan) dan kirim POST streaming ke /v1/chat/completions dengan model=identifier dari /v1/models; sesi tetap lokal in-memory (asal localStorage, tidak dipersist). Attach gambar lokal (FileReader) dikirim sebagai image_url dataUrl seperti asal. -->
<script setup>
import { computed, inject, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import ModelSelectModal from "@/shared/components/ModelSelectModal.vue";
import ChatMarkdown from "./ChatMarkdown.vue";

const STORAGE_KEY = "9router-rs.basicChat.v1";
const openDashboardSidebar = inject("openDashboardSidebar", null);
const EFFORT_OPTIONS = [
  { value: "", label: "Auto" },
  { value: "low", label: "Low" },
  { value: "medium", label: "Medium" },
  { value: "high", label: "High" },
  { value: "xhigh", label: "Max" },
];

// ponytail: katalog awal dari GET /v1/models + /api/combos nyata, picker memakai ModelSelectModal shared + slash command /models; sesi & pilihan dipersist di localStorage.
const providerGroups = ref([]);
const comboItems = ref([]);
const modelCapsMap = ref({});
const selectedModelsMap = ref(new Map());
const sessions = ref([]);
const activeSessionId = ref("");
const activeProviderId = ref("");
const activeModelId = ref("");
const reasoningEffort = ref("");
const draft = ref("");
const attachments = ref([]);
const modelMenuOpen = ref(false);
const historyOpen = ref(false);
const slashActiveIndex = ref(0);
const fileInputRef = ref(null);
const draftInputRef = ref(null);
const historyButtonRef = ref(null);
const historyMenuRef = ref(null);
const editingSessionId = ref("");
const editingSessionTitle = ref("");
const renameInputRef = ref(null);
const messagesContainerRef = ref(null);
const shouldAutoScroll = ref(true);
const reasoningToggleMap = ref(new Map());
const copiedMessageId = ref("");
const loadingData = ref(true);
const isSending = ref(false);
const loadError = ref("");
let abortController = null;

function restorePersistedState() {
  try {
    const raw = globalThis.localStorage?.getItem(STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return;
    if (Array.isArray(parsed.sessions)) {
      sessions.value = parsed.sessions
        .filter((s) => s && typeof s === "object" && typeof s.id === "string")
        .map((s) => ({
          ...s,
          pinned: Boolean(s.pinned),
          messages: Array.isArray(s.messages)
            ? s.messages.map((m) =>
                m?.status === "streaming"
                  ? { ...m, status: m.content ? "done" : "error" }
                  : m,
              )
            : [],
        }));
    }
    if (typeof parsed.activeSessionId === "string") activeSessionId.value = parsed.activeSessionId;
    if (typeof parsed.activeProviderId === "string") activeProviderId.value = parsed.activeProviderId;
    if (typeof parsed.activeModelId === "string") activeModelId.value = parsed.activeModelId;
    if (typeof parsed.reasoningEffort === "string") reasoningEffort.value = parsed.reasoningEffort;
    if (Array.isArray(parsed.selectedModels)) {
      const m = new Map();
      for (const item of parsed.selectedModels) {
        if (item?.id) m.set(item.id, item);
      }
      selectedModelsMap.value = m;
    }
  } catch {
    // abaikan storage korup
  }
}

function persistState() {
  try {
    const payload = {
      sessions: sessions.value,
      activeSessionId: activeSessionId.value,
      activeProviderId: activeProviderId.value,
      activeModelId: activeModelId.value,
      reasoningEffort: reasoningEffort.value,
      selectedModels: [...selectedModelsMap.value.values()],
    };
    globalThis.localStorage?.setItem(STORAGE_KEY, JSON.stringify(payload));
  } catch {
    try {
      // Fallback bila lampiran base64 melebihi kuota localStorage: simpan teks chat saja.
      const strippedSessions = sessions.value.map((s) => ({
        ...s,
        messages: (s.messages || []).map((m) => ({ ...m, attachments: [] })),
      }));
      globalThis.localStorage?.setItem(
        STORAGE_KEY,
        JSON.stringify({
          sessions: strippedSessions,
          activeSessionId: activeSessionId.value,
          activeProviderId: activeProviderId.value,
          activeModelId: activeModelId.value,
          reasoningEffort: reasoningEffort.value,
          selectedModels: [...selectedModelsMap.value.values()],
        }),
      );
    } catch {
      // abaikan bila localStorage tidak tersedia
    }
  }
}

let persistTimer = null;

function flushPersistState() {
  if (persistTimer) {
    clearTimeout(persistTimer);
    persistTimer = null;
  }
  persistState();
}

function schedulePersistState() {
  if (isSending.value) return;
  if (persistTimer) clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    persistTimer = null;
    persistState();
  }, 400);
}

restorePersistedState();
watch(
  [sessions, activeSessionId, activeProviderId, activeModelId, reasoningEffort, selectedModelsMap],
  schedulePersistState,
);

function createId() {
  if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID();
  return `chat_${Date.now()}_${Math.random().toString(16).slice(2)}`;
}

const modelIndex = computed(() => {
  const map = new Map();
  for (const group of providerGroups.value) {
    for (const model of group.models) {
      map.set(model.id, { ...model, providerId: group.providerId, providerName: group.providerName });
    }
  }
  for (const [id, model] of selectedModelsMap.value.entries()) {
    if (!map.has(id)) map.set(id, model);
  }
  return map;
});

const activeProviderGroup = computed(
  () => providerGroups.value.find((g) => g.providerId === activeProviderId.value) || providerGroups.value[0] || null,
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
const sessionItems = computed(() =>
  [...sessions.value].sort((a, b) => {
    const pinDiff = (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0);
    if (pinDiff !== 0) return pinDiff;
    return new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime();
  }),
);
const canSend = computed(() => Boolean(activeModel.value) && !isSending.value && (draft.value.trim() !== "" || attachments.value.length > 0));
const modelLabel = computed(() => (activeModel.value ? `${activeModel.value.name}` : "Select model"));
const modelSubLabel = computed(() => (activeModel.value ? activeModel.value.requestModel : "Choose from connected providers"));
const currentEffortLabel = computed(
  () => EFFORT_OPTIONS.find((o) => o.value === reasoningEffort.value)?.label || "Auto",
);

const slashModelQuery = computed(() => {
  const m = draft.value.match(/^\/m(?:odels?)?(?:\s+(.*))?$/i);
  if (!m) return null;
  return (m[1] || "").trim().toLowerCase();
});
const slashMenuOpen = computed(() => slashModelQuery.value !== null && !modelMenuOpen.value);
const slashModelOptions = computed(() => {
  if (!slashMenuOpen.value) return [];
  const q = slashModelQuery.value || "";
  const seen = new Set();
  const list = [];
  for (const combo of comboItems.value) {
    const name = combo?.name;
    if (!name || seen.has(name)) continue;
    seen.add(name);
    list.push({ id: name, value: name, name, kind: "combo", subtitle: "Combo" });
  }
  for (const group of providerGroups.value) {
    for (const model of group.models) {
      if (!model?.id || seen.has(model.id)) continue;
      seen.add(model.id);
      list.push({
        id: model.id,
        value: model.id,
        name: model.name || model.id,
        kind: "model",
        subtitle: group.providerName || model.id,
      });
    }
  }
  if (!q) return list.slice(0, 24);
  return list
    .filter((item) => item.name.toLowerCase().includes(q) || item.value.toLowerCase().includes(q) || item.subtitle.toLowerCase().includes(q))
    .slice(0, 24);
});

watch(slashModelOptions, (opts) => {
  if (slashActiveIndex.value >= opts.length) {
    slashActiveIndex.value = 0;
  }
});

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
    pinned: false,
    messages: [],
  };
}

function resizeDraftTextarea() {
  const el = draftInputRef.value;
  if (!el) return;
  el.style.height = "22px";
  el.style.height = `${Math.max(22, Math.min(el.scrollHeight, 132))}px`;
}

watch(
  draft,
  () => {
    resizeDraftTextarea();
  },
  { flush: "post" },
);

function isNearBottom(el, threshold = 96) {
  if (!el) return true;
  return el.scrollHeight - el.scrollTop - el.clientHeight <= threshold;
}

function handleMessagesScroll() {
  shouldAutoScroll.value = isNearBottom(messagesContainerRef.value, 96);
}

async function scrollToBottom(behavior = "auto") {
  await nextTick();
  const el = messagesContainerRef.value;
  if (!el) return;
  if (typeof el.scrollTo === "function") {
    el.scrollTo({ top: el.scrollHeight, behavior });
  } else {
    el.scrollTop = el.scrollHeight;
  }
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
  shouldAutoScroll.value = true;
  scrollToBottom("auto");
}

function handleSelectSession(sessionId) {
  if (editingSessionId.value === sessionId) return;
  const session = sessions.value.find((s) => s.id === sessionId);
  if (!session) return;
  activeSessionId.value = sessionId;
  activeProviderId.value = session.providerId || activeProviderId.value;
  activeModelId.value = session.modelId || activeModelId.value;
  cancelRenameSession();
  historyOpen.value = false;
  shouldAutoScroll.value = true;
  scrollToBottom("auto");
}

function handleTogglePinSession(sessionId) {
  sessions.value = sessions.value.map((s) => (s.id === sessionId ? { ...s, pinned: !s.pinned } : s));
}

async function startRenameSession(session) {
  if (!session?.id) return;
  editingSessionId.value = session.id;
  editingSessionTitle.value = session.title || "";
  await nextTick();
  const el = Array.isArray(renameInputRef.value) ? renameInputRef.value[0] : renameInputRef.value;
  el?.focus();
  el?.select?.();
}

function commitRenameSession(sessionId) {
  if (editingSessionId.value !== sessionId) return;
  const nextTitle = editingSessionTitle.value.trim();
  if (nextTitle) {
    sessions.value = sessions.value.map((s) => (s.id === sessionId ? { ...s, title: nextTitle } : s));
  }
  cancelRenameSession();
}

function cancelRenameSession() {
  editingSessionId.value = "";
  editingSessionTitle.value = "";
}

function handleDeleteSession(sessionId) {
  if (!sessionId) return;
  const nextSessions = sessions.value.filter((s) => s.id !== sessionId);
  sessions.value = nextSessions;
  if (editingSessionId.value === sessionId) {
    cancelRenameSession();
  }
  if (activeSessionId.value === sessionId) {
    const sortedNext = [...nextSessions].sort((a, b) => {
      const pinDiff = (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0);
      if (pinDiff !== 0) return pinDiff;
      return new Date(b.updatedAt).getTime() - new Date(a.updatedAt).getTime();
    });
    const fallback = sortedNext[0] || null;
    if (fallback) {
      activeSessionId.value = fallback.id;
      activeProviderId.value = fallback.providerId || activeProviderId.value;
      activeModelId.value = fallback.modelId || activeModelId.value;
    } else {
      activeSessionId.value = "";
    }
  }
}

function handleDeleteCurrentChat() {
  handleDeleteSession(activeSessionId.value);
}

function handleSelectModel(selected) {
  const modelId = typeof selected === "string" ? selected : selected?.value || selected?.id || "";
  if (!modelId) return;
  let model = modelIndex.value.get(modelId);
  if (!model) {
    const slash = modelId.indexOf("/");
    const providerId = slash > 0 ? modelId.slice(0, slash) : "combo";
    model = {
      id: modelId,
      requestModel: modelId,
      name: selected?.name || modelId,
      providerId,
      providerName: providerId,
    };
    const nextMap = new Map(selectedModelsMap.value);
    nextMap.set(modelId, model);
    selectedModelsMap.value = nextMap;
  }
  const current = sessions.value.find((s) => s.id === activeSessionId.value);
  if (current) {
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

function updateSession(sessionId, updater) {
  sessions.value = sessions.value.map((s) => (s.id === sessionId ? updater({ ...s, messages: [...s.messages] }) : s));
}

function buildUserContent(message) {
  const text = textValue(message.content).trim();
  const atts = Array.isArray(message.attachments) ? message.attachments : [];
  if (atts.length === 0) return text;
  const content = [];
  if (text) content.push({ type: "text", text });
  for (const a of atts) if (a?.dataUrl) content.push({ type: "image_url", image_url: { url: a.dataUrl } });
  return content.length > 0 ? content : text;
}

function extractPartText(parts) {
  let content = "";
  let reasoning = "";
  for (const part of parts) {
    if (typeof part === "string") {
      content += part;
      continue;
    }
    if (!part || typeof part !== "object") continue;
    if (part.type === "thinking" || part.type === "reasoning") {
      reasoning += part.thinking || part.reasoning || part.text || "";
    } else if (typeof part.text === "string") {
      content += part.text;
    } else if (typeof part.thinking === "string") {
      reasoning += part.thinking;
    }
  }
  return { content, reasoning };
}

function readAssistantDelta(chunk) {
  let content = "";
  let reasoning = "";
  const choice = chunk?.choices?.[0];
  const delta = choice?.delta;
  if (delta && typeof delta === "object") {
    if (typeof delta.reasoning_content === "string") reasoning += delta.reasoning_content;
    if (typeof delta.reasoning === "string") reasoning += delta.reasoning;
    if (typeof delta.content === "string") content += delta.content;
    else if (Array.isArray(delta.content)) {
      const p = extractPartText(delta.content);
      content += p.content;
      reasoning += p.reasoning;
    }
  }
  const msg = choice?.message;
  if (msg && typeof msg === "object") {
    if (typeof msg.reasoning_content === "string") reasoning += msg.reasoning_content;
    if (typeof msg.reasoning === "string") reasoning += msg.reasoning;
    if (typeof msg.content === "string") content += msg.content;
    else if (Array.isArray(msg.content)) {
      const p = extractPartText(msg.content);
      content += p.content;
      reasoning += p.reasoning;
    }
  }
  if (typeof chunk?.output_text === "string") content += chunk.output_text;
  if (!choice && typeof chunk?.delta === "string") {
    if (chunk.type === "response.reasoning_summary_text.delta" || chunk.type === "response.reasoning_text.delta") {
      reasoning += chunk.delta;
    } else if (chunk.type === "response.output_text.delta") {
      content += chunk.delta;
    }
  }
  return { content, reasoning };
}

function splitThinkTags(raw) {
  if (typeof raw !== "string" || !raw.includes("<think>")) {
    return { reasoning: "", content: raw || "" };
  }
  const thoughts = [];
  let cleaned = raw.replace(/<think>([\s\S]*?)<\/think>/gi, (_, inner) => {
    if (inner && inner.trim()) thoughts.push(inner.trim());
    return "";
  });
  const openIdx = cleaned.search(/<think>/i);
  if (openIdx !== -1) {
    const trailing = cleaned.slice(openIdx + 7).trim();
    if (trailing) thoughts.push(trailing);
    cleaned = cleaned.slice(0, openIdx);
  }
  return {
    reasoning: thoughts.join("\n\n"),
    content: cleaned.replace(/^\s+/, ""),
  };
}

function getMessageView(message) {
  const rawContent = textValue(message?.content);
  const explicitReasoning = typeof message?.reasoning === "string" ? message.reasoning : "";
  if (explicitReasoning) {
    return { reasoning: explicitReasoning, content: rawContent };
  }
  return splitThinkTags(rawContent);
}

function isReasoningOpen(message) {
  if (reasoningToggleMap.value.has(message.id)) {
    return reasoningToggleMap.value.get(message.id);
  }
  return message.status === "streaming" && !getMessageView(message).content;
}

function toggleReasoning(message) {
  const messageId = typeof message === "string" ? message : message?.id;
  if (!messageId) return;
  const current = typeof message === "object" ? isReasoningOpen(message) : (reasoningToggleMap.value.get(messageId) ?? false);
  const next = new Map(reasoningToggleMap.value);
  next.set(messageId, !current);
  reasoningToggleMap.value = next;
}

function copyMessageText(message) {
  const text = getMessageView(message).content || textValue(message?.content);
  if (!text) return;
  navigator.clipboard?.writeText(text).catch(() => {});
  copiedMessageId.value = message.id;
  setTimeout(() => {
    if (copiedMessageId.value === message.id) copiedMessageId.value = "";
  }, 1500);
}

function makeSessionTitle(text) {
  const t = (text || "").trim();
  return t ? t.slice(0, 60) : "New chat";
}

async function streamAssistantReply(sessionId, assistantMessageId, model) {
  isSending.value = true;
  abortController?.abort();
  abortController = new AbortController();

  const sessionAfter = sessions.value.find((s) => s.id === sessionId);
  const allMessages = sessionAfter?.messages || [];
  const targetIdx = allMessages.findIndex((m) => m.id === assistantMessageId);
  const historySlice = targetIdx >= 0 ? allMessages.slice(0, targetIdx) : allMessages;
  const requestMessages = historySlice.map((m) => ({
    role: m.role,
    content: m.role === "user" ? buildUserContent(m) : m.content,
  }));

  try {
    const payload = {
      model: model.requestModel || model.id,
      messages: requestMessages,
      stream: true,
    };
    if (reasoningEffort.value) {
      payload.reasoning_effort = reasoningEffort.value;
    }
    const response = await fetch("/v1/chat/completions", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json", Accept: "text/event-stream" },
      body: JSON.stringify(payload),
      signal: abortController.signal,
    });
    if (!response.ok) {
      const err = await response.json().catch(() => ({}));
      throw new Error(textValue(err.error || err.message || `Request failed (${response.status})`));
    }
    const reader = response.body?.getReader();
    if (!reader) {
      const data = await response.json().catch(() => ({}));
      const parsedFallback = readAssistantDelta(data);
      const fallback = parsedFallback.content || textValue(data?.choices?.[0]?.message?.content || data?.output_text || "");
      const fallbackReasoning = parsedFallback.reasoning;
      updateSession(sessionId, (s) => ({
        ...s,
        updatedAt: new Date().toISOString(),
        messages: s.messages.map((m) =>
          m.id === assistantMessageId
            ? { ...m, content: fallback, reasoning: fallbackReasoning, status: "done" }
            : m,
        ),
      }));
      return;
    }
    const decoder = new TextDecoder();
    let buffer = "";
    let assistantText = "";
    let assistantReasoning = "";
    let pendingFlush = false;
    let rafId = null;

    const applyStreamSnapshot = (status = "streaming", updatedAt = null) => {
      updateSession(sessionId, (s) => ({
        ...s,
        ...(updatedAt ? { updatedAt } : {}),
        messages: s.messages.map((m) =>
          m.id === assistantMessageId
            ? {
                ...m,
                content: assistantText || m.content,
                reasoning: assistantReasoning || m.reasoning || "",
                status,
              }
            : m,
        ),
      }));
    };

    const scheduleStreamFlush = () => {
      if (pendingFlush) return;
      pendingFlush = true;
      const tick = () => {
        pendingFlush = false;
        rafId = null;
        applyStreamSnapshot("streaming");
      };
      if (typeof globalThis.requestAnimationFrame === "function") {
        rafId = globalThis.requestAnimationFrame(tick);
      } else {
        rafId = setTimeout(tick, 32);
      }
    };

    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split(/\r?\n/);
        buffer = lines.pop() || "";
        let changed = false;
        for (const line of lines) {
          const trimmed = line.trim();
          if (!trimmed.startsWith("data:")) continue;
          const raw = trimmed.slice(5).trim();
          if (!raw || raw === "[DONE]") continue;
          try {
            const piece = readAssistantDelta(JSON.parse(raw));
            if (piece.reasoning) {
              assistantReasoning += piece.reasoning;
              changed = true;
            }
            if (piece.content) {
              assistantText += piece.content;
              changed = true;
            }
          } catch { /* abaikan chunk rusak */ }
        }
        if (changed) {
          scheduleStreamFlush();
        }
      }
    } finally {
      if (rafId !== null) {
        if (typeof globalThis.cancelAnimationFrame === "function") {
          globalThis.cancelAnimationFrame(rafId);
        } else {
          clearTimeout(rafId);
        }
      }
    }
    applyStreamSnapshot("done", new Date().toISOString());
  } catch (error) {
    if (error.name !== "AbortError") {
      const errorText = textValue(error?.message || error);
      updateSession(sessionId, (s) => ({ ...s, messages: s.messages.map((m) => (m.id === assistantMessageId ? { ...m, content: m.content || `Error: ${errorText}`, status: "error" } : m)) }));
    } else {
      // Stop: tutup pesan streaming agar kursor berkedip tidak menempel selamanya.
      updateSession(sessionId, (s) => ({ ...s, messages: s.messages.map((m) => (m.id === assistantMessageId ? { ...m, status: m.content ? "done" : "error" } : m)) }));
    }
  } finally {
    isSending.value = false;
    flushPersistState();
  }
}

// ponytail: kirim POST streaming ke /v1/chat/completions nyata (/api/dashboard/chat/completions tidak ada di backend Rust); model = identifier /v1/models.
async function handleSend() {
  const model = activeModel.value;
  const text = draft.value.trim();
  if (!model || isSending.value || (!text && attachments.value.length === 0)) return;
  if (!activeSessionId.value || !sessions.value.find((s) => s.id === activeSessionId.value)) {
    handleNewChat();
  }
  const sessionId = activeSessionId.value;
  const userMessage = { id: createId(), role: "user", content: text, attachments: [...attachments.value], status: "done" };
  const assistantMessageId = createId();
  updateSession(sessionId, (s) => ({
    ...s,
    title: s.title === "New chat" ? makeSessionTitle(text) : s.title,
    updatedAt: new Date().toISOString(),
    messages: [
      ...s.messages,
      userMessage,
      {
        id: assistantMessageId,
        role: "assistant",
        content: "",
        reasoning: "",
        status: "streaming",
        modelName: model.name,
        modelProviderId: model.providerId,
      },
    ],
  }));
  draft.value = "";
  attachments.value = [];
  shouldAutoScroll.value = true;
  scrollToBottom("smooth");
  await streamAssistantReply(sessionId, assistantMessageId, model);
}

function handleStop() {
  abortController?.abort();
}

function handleSlashSelect(item) {
  handleSelectModel(item);
  draft.value = "";
  slashActiveIndex.value = 0;
}

function handleKeyDown(event) {
  if (slashMenuOpen.value) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (slashModelOptions.value.length > 0) {
        slashActiveIndex.value = (slashActiveIndex.value + 1) % slashModelOptions.value.length;
      }
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (slashModelOptions.value.length > 0) {
        slashActiveIndex.value =
          (slashActiveIndex.value - 1 + slashModelOptions.value.length) % slashModelOptions.value.length;
      }
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      draft.value = "";
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      const chosen = slashModelOptions.value[slashActiveIndex.value] || slashModelOptions.value[0];
      if (chosen) {
        handleSlashSelect(chosen);
      } else {
        draft.value = "";
        modelMenuOpen.value = true;
      }
      return;
    }
  }
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    handleSend();
  }
}

function handleClickOutside(event) {
  if (!historyOpen.value) return;
  if (historyButtonRef.value && historyButtonRef.value.contains(event.target)) return;
  if (historyMenuRef.value && !historyMenuRef.value.contains(event.target)) {
    historyOpen.value = false;
    cancelRenameSession();
  }
}
// ponytail: katalog awal dari GET /v1/models + /api/combos nyata; caps disimpan untuk ModelSelectModal.
onMounted(async () => {
  document.addEventListener("mousedown", handleClickOutside);
  window.addEventListener("beforeunload", flushPersistState);
  loadingData.value = true;
  try {
    const [res, combosRes] = await Promise.all([
      fetch("/v1/models", { credentials: "same-origin", cache: "no-store" }),
      fetch("/api/combos", { credentials: "same-origin", cache: "no-store" }).catch(() => null),
    ]);
    if (combosRes?.ok) {
      const combosData = await combosRes.json().catch(() => ({}));
      if (Array.isArray(combosData?.combos)) {
        comboItems.value = combosData.combos;
        const nextMap = new Map(selectedModelsMap.value);
        for (const c of combosData.combos) {
          if (c?.name && !nextMap.has(c.name)) {
            nextMap.set(c.name, {
              id: c.name,
              requestModel: c.name,
              name: c.name,
              providerId: "combo",
              providerName: "combo",
            });
          }
        }
        selectedModelsMap.value = nextMap;
      }
    }
    if (!res.ok) { const errBody = await res.json().catch(() => null); throw new Error(errBody?.error ? String(errBody.error) : `HTTP ${res.status}`); }
    const data = await res.json().catch(() => ({}));
    const items = Array.isArray(data) ? data : Array.isArray(data?.data) ? data.data : [];
    const groups = new Map();
    const caps = {};
    for (const item of items) {
      const id = typeof item?.id === "string" ? item.id : "";
      if (!id) continue;
      if (item?.capabilities && typeof item.capabilities === "object") {
        caps[id] = item.capabilities;
      }
      const providerId = typeof item.owned_by === "string" && item.owned_by ? item.owned_by : id.split("/")[0] || "other";
      const name = id.startsWith(`${providerId}/`) ? id.slice(providerId.length + 1) : id;
      if (!groups.has(providerId)) groups.set(providerId, { providerId, providerName: providerId, models: [] });
      groups.get(providerId).models.push({ id, requestModel: id, name });
    }
    modelCapsMap.value = caps;
    const normalized = [...groups.values()].filter((g) => g.models.length > 0);
    if (normalized.length > 0) {
      providerGroups.value = normalized;
    }
    if (!activeModelId.value || !modelIndex.value.has(activeModelId.value)) {
      const firstCombo = comboItems.value[0];
      const firstModel = normalized[0]?.models?.[0];
      if (firstCombo?.name) {
        activeProviderId.value = "combo";
        activeModelId.value = firstCombo.name;
      } else if (firstModel) {
        activeProviderId.value = firstModel.providerId || normalized[0].providerId;
        activeModelId.value = firstModel.id;
      }
    }
  } catch (e) { loadError.value = e?.message || "Failed to load models"; }
  loadingData.value = false;
  scrollToBottom("auto");
});

watch(
  () => {
    const msgs = currentMessages.value;
    const last = msgs[msgs.length - 1];
    return [activeSessionId.value, msgs.length, textValue(last?.content), last?.reasoning || "", last?.status || ""];
  },
  ([nextSessionId], [prevSessionId]) => {
    if (nextSessionId !== prevSessionId) {
      shouldAutoScroll.value = true;
      scrollToBottom("auto");
      return;
    }
    if (shouldAutoScroll.value) {
      scrollToBottom("auto");
    }
  },
  { flush: "post" },
);
onUnmounted(() => {
  document.removeEventListener("mousedown", handleClickOutside);
  window.removeEventListener("beforeunload", flushPersistState);
  flushPersistState();
  abortController?.abort();
});
</script>

<template>
  <div class="relative flex-1 flex flex-col h-full min-h-0 min-w-0 bg-bg text-text-main overflow-hidden">
    <header class="relative flex shrink-0 items-center justify-between gap-2 px-4 lg:px-6 py-2 lg:py-4 z-20">
      <div class="flex flex-1 basis-0 min-w-0 items-center gap-2">
        <button
          v-if="openDashboardSidebar"
          type="button"
          class="lg:hidden inline-flex size-9 -ml-1.5 shrink-0 items-center justify-center rounded-full text-text-main/80 hover:text-primary hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
          aria-label="Open navigation"
          @click="openDashboardSidebar"
        >
          <span class="material-symbols-outlined leading-none" style="font-size: 20px">menu</span>
        </button>

        <button
          type="button"
          :aria-expanded="modelMenuOpen"
          aria-haspopup="dialog"
          class="hidden sm:inline-flex h-9 max-w-[210px] shrink-0 items-center gap-1.5 rounded-full lg-inset px-3 text-xs font-medium text-text-muted transition hover:bg-surface-3 hover:text-text-main"
          @click="modelMenuOpen = true"
        >
          <span class="material-symbols-outlined shrink-0 text-primary" style="font-size: 14px">
            {{ activeModel?.providerId === "combo" ? "layers" : "smart_toy" }}
          </span>
          <span class="truncate text-text-main/85">{{ modelLabel }}</span>
          <span class="material-symbols-outlined shrink-0 text-text-muted" style="font-size: 14px">expand_more</span>
        </button>

        <ModelSelectModal
          :is-open="modelMenuOpen"
          :selected-model="activeModelId"
          :model-caps="modelCapsMap"
          title="Select Model"
          @select="handleSelectModel"
          @close="modelMenuOpen = false"
          @update:is-open="(v) => (modelMenuOpen = v)"
        />
      </div>

      <div class="flex min-w-0 max-w-[46%] shrink items-center justify-center px-2">
        <span class="truncate text-sm font-medium text-text-main/80">
          {{ currentSession?.title || "New chat" }}
        </span>
      </div>

      <div class="flex flex-1 basis-0 shrink-0 items-center justify-end">
        <div class="flex h-9 items-center gap-0.5 rounded-full lg-inset p-0.5">
          <button
            type="button"
            aria-label="New chat"
            title="New chat"
            class="inline-flex h-8 w-8 items-center justify-center rounded-full text-text-muted transition hover:bg-surface-3 hover:text-text-main"
            @click="() => { handleNewChat(); historyOpen = false; }"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-4 w-4">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </button>
          <button
            ref="historyButtonRef"
            type="button"
            :aria-expanded="historyOpen"
            aria-haspopup="dialog"
            aria-controls="chat-history-menu"
            aria-label="History"
            title="History"
            class="inline-flex h-8 items-center justify-center gap-1.5 rounded-full px-2 sm:px-2.5 text-xs font-medium text-text-muted transition hover:bg-surface-3 hover:text-text-main"
            @click="() => { historyOpen = !historyOpen; if (!historyOpen) cancelRenameSession(); }"
          >
            <span class="material-symbols-outlined shrink-0" style="font-size: 16px">history</span>
            <span class="hidden sm:inline">History</span>
          </button>
          <button
            type="button"
            aria-label="Clear current chat"
            title="Clear current chat"
            :disabled="!activeSessionId || sessions.length === 0"
            class="inline-flex h-8 w-8 items-center justify-center rounded-full text-text-muted transition hover:bg-red-500/10 hover:text-red-400 disabled:cursor-not-allowed disabled:opacity-40"
            @click="handleDeleteCurrentChat"
          >
            <span class="material-symbols-outlined shrink-0" style="font-size: 16px">delete_outline</span>
          </button>
        </div>
      </div>
    </header>

    <div
      v-if="historyOpen"
      id="chat-history-menu"
      ref="historyMenuRef"
      role="dialog"
      aria-label="Recent chats"
      class="absolute right-4 lg:right-6 top-[56px] lg:top-[64px] z-30 w-[min(390px,calc(100vw-2rem))] rounded-2xl border border-border bg-surface p-2 shadow-[var(--lg-shadow)]"
      @mousedown.stop
    >
        <div class="flex items-center justify-between px-2.5 py-1.5">
          <p class="text-xs font-medium text-text-muted">Recent chats</p>
          <button
            type="button"
            class="text-xs font-medium text-primary hover:underline"
            @click="() => { handleNewChat(); cancelRenameSession(); historyOpen = false; }"
          >
            + New chat
          </button>
        </div>
        <div class="max-h-[48vh] space-y-1.5 overflow-y-auto p-1 custom-scrollbar">
          <div v-if="sessionItems.length === 0" class="rounded-xl border border-dashed border-border bg-surface-2 p-3 text-xs text-text-muted">
            No conversations yet.
          </div>
          <template v-else>
            <div
              v-for="session in sessionItems"
              :key="session.id"
              :class="[
                'group rounded-xl border px-3 py-2 transition',
                session.id === activeSessionId
                  ? 'border-primary/40 bg-primary/10'
                  : 'border-border bg-surface-2 hover:bg-surface-3/60',
              ]"
            >
              <form
                v-if="editingSessionId === session.id"
                class="flex items-center gap-1.5"
                @submit.prevent="commitRenameSession(session.id)"
              >
                <input
                  ref="renameInputRef"
                  v-model="editingSessionTitle"
                  type="text"
                  maxlength="80"
                  placeholder="Chat name"
                  class="h-7 min-w-0 flex-1 rounded-lg border border-primary/50 bg-surface px-2.5 text-xs text-text-main outline-none"
                  @keydown.esc.prevent.stop="cancelRenameSession"
                />
                <button
                  type="submit"
                  aria-label="Save name"
                  title="Simpan"
                  class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-primary text-primary-foreground transition hover:opacity-90"
                >
                  <span class="material-symbols-outlined" style="font-size: 14px">check</span>
                </button>
                <button
                  type="button"
                  aria-label="Cancel rename"
                  title="Batal"
                  class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-border bg-surface text-text-muted transition hover:bg-surface-3 hover:text-text-main"
                  @click="cancelRenameSession"
                >
                  <span class="material-symbols-outlined" style="font-size: 14px">close</span>
                </button>
              </form>

              <div v-else class="flex items-center justify-between gap-2">
                <button
                  type="button"
                  class="min-w-0 flex-1 text-left"
                  @click="handleSelectSession(session.id)"
                >
                  <div class="flex items-center gap-1.5">
                    <svg
                      v-if="session.pinned"
                      viewBox="0 0 24 24"
                      fill="currentColor"
                      aria-hidden="true"
                      class="h-3 w-3 shrink-0 text-primary"
                    >
                      <path d="M16 12V4h1V2H7v2h1v8l-2 2v2h5.2v6h1.6v-6H18v-2l-2-2z" />
                    </svg>
                    <p class="truncate text-[13px] font-medium text-text-main">{{ session.title }}</p>
                  </div>
                  <p class="mt-0.5 truncate text-[11px] text-text-muted">{{ getLatestText(session) }}</p>
                </button>

                <div class="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    :aria-label="session.pinned ? 'Unpin chat' : 'Pin chat'"
                    :title="session.pinned ? 'Unpin chat' : 'Pin chat'"
                    :class="[
                      'inline-flex h-7 w-7 items-center justify-center rounded-lg transition',
                      session.pinned
                        ? 'bg-primary/15 text-primary hover:bg-primary/25'
                        : 'text-text-muted hover:bg-surface hover:text-text-main',
                    ]"
                    @click.stop="handleTogglePinSession(session.id)"
                  >
                    <svg
                      viewBox="0 0 24 24"
                      :fill="session.pinned ? 'currentColor' : 'none'"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      aria-hidden="true"
                      class="h-3.5 w-3.5"
                    >
                      <path d="M12 17v5" />
                      <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                    </svg>
                  </button>
                  <button
                    type="button"
                    aria-label="Rename chat"
                    title="Edit nama"
                    class="inline-flex h-7 w-7 items-center justify-center rounded-lg text-text-muted transition hover:bg-surface hover:text-text-main"
                    @click.stop="startRenameSession(session)"
                  >
                    <span class="material-symbols-outlined" style="font-size: 14px">edit</span>
                  </button>
                  <button
                    type="button"
                    aria-label="Delete chat"
                    title="Hapus chat"
                    class="inline-flex h-7 w-7 items-center justify-center rounded-lg text-text-muted transition hover:bg-red-500/15 hover:text-red-400"
                    @click.stop="handleDeleteSession(session.id)"
                  >
                    <span class="material-symbols-outlined" style="font-size: 14px">delete_outline</span>
                  </button>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>

      <div v-if="loadError" class="mx-auto mt-3 w-full max-w-3xl px-4">
        <div class="rounded-xl border border-rose-500/20 bg-rose-500/10 px-4 py-2.5 text-rose-100">
          <div class="flex items-start gap-2.5">
            <span class="material-symbols-outlined" style="font-size: 18px">error</span>
            <p class="text-xs leading-5">{{ loadError }}</p>
          </div>
        </div>
      </div>

      <div class="relative flex flex-1 flex-col min-h-0">
        <div ref="messagesContainerRef" class="flex-1 min-h-0 overflow-y-auto py-6 custom-scrollbar" @scroll="handleMessagesScroll">
          <div v-if="currentMessages.length === 0" class="flex min-h-[55vh] items-center justify-center px-4 text-center">
            <div class="max-w-md space-y-3">
              <div class="mx-auto flex size-12 items-center justify-center rounded-2xl border border-border bg-surface-2 text-text-main">
                <span class="material-symbols-outlined" style="font-size: 24px">chat</span>
              </div>
              <div class="space-y-1.5">
                <h2 class="text-lg font-semibold text-text-main">Start a conversation</h2>
                <p class="text-xs leading-5 text-text-muted">
                  Pilih model atau ketik <code class="rounded bg-surface-2 px-1 py-0.5 font-mono">/models</code> lalu mulai chat.
                </p>
              </div>
            </div>
          </div>

          <div v-else class="mx-auto flex w-full max-w-3xl flex-col gap-6 px-4">
            <template v-for="message in currentMessages" :key="message.id">
              <!-- User bubble (kanan, gaya Claude) -->
              <div v-if="message.role === 'user'" class="flex w-full justify-end">
                <div class="max-w-[min(82%,36rem)] rounded-2xl bg-surface-2 px-4 py-2.5 text-text-main/85">
                  <div v-if="message.attachments?.length" class="mb-2 grid grid-cols-2 gap-2 sm:grid-cols-3">
                    <a v-for="attachment in message.attachments" :key="attachment.id" :href="attachment.dataUrl" target="_blank" rel="noreferrer" class="overflow-hidden rounded-xl border border-border bg-surface">
                      <img :src="attachment.dataUrl" :alt="attachment.name" class="h-28 w-full object-cover" loading="lazy" decoding="async" />
                    </a>
                  </div>
                  <div v-if="textValue(message.content)" class="whitespace-pre-wrap break-words text-[14px] leading-[1.6]">{{ textValue(message.content) }}</div>
                </div>
              </div>

              <!-- Assistant prose (kiri, clean full-width tanpa box berat) -->
              <div v-else class="flex w-full flex-col items-start text-text-main">
                <div v-if="getMessageView(message).reasoning" class="mb-2.5 w-full">
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 text-xs text-text-muted transition hover:text-text-main"
                    @click="toggleReasoning(message)"
                  >
                    <span>{{ message.status === "streaming" && !getMessageView(message).content ? "Thinking..." : "Thought process" }}</span>
                    <svg
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      aria-hidden="true"
                      :class="['h-3.5 w-3.5 transition-transform', isReasoningOpen(message) ? 'rotate-90' : '']"
                    >
                      <path d="m9 18 6-6-6-6" />
                    </svg>
                  </button>
                  <div
                    v-if="isReasoningOpen(message)"
                    class="mt-2 max-h-56 overflow-y-auto border-l-2 border-border/70 pl-3 whitespace-pre-wrap break-words text-[12.5px] leading-relaxed text-text-muted custom-scrollbar"
                  >
                    {{ getMessageView(message).reasoning }}
                  </div>
                </div>

                <ChatMarkdown
                  v-if="getMessageView(message).content"
                  :content="getMessageView(message).content"
                  :is-error="message.status === 'error'"
                />
                <span
                  v-else-if="message.status === 'streaming'"
                  class="inline-block h-4 w-1.5 animate-pulse rounded-xs bg-text-muted/70"
                />

                <div
                  v-if="message.status !== 'streaming' && (getMessageView(message).content || message.status === 'error')"
                  class="mt-2 flex items-center gap-1.5 text-xs text-text-muted/75"
                >
                  <button
                    type="button"
                    aria-label="Copy response"
                    :title="copiedMessageId === message.id ? 'Copied' : 'Copy'"
                    class="inline-flex h-6 w-6 items-center justify-center rounded-md transition hover:bg-surface-2 hover:text-text-main"
                    @click="copyMessageText(message)"
                  >
                    <svg v-if="copiedMessageId === message.id" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-3.5 w-3.5 text-primary">
                      <path d="M20 6 9 17l-5-5" />
                    </svg>
                    <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-3.5 w-3.5">
                      <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
                      <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
                    </svg>
                  </button>
                  <span v-if="message.modelName || activeModel?.name" class="truncate text-xs text-text-muted/75">
                    {{ message.modelName || activeModel?.name }}
                  </span>
                </div>
              </div>
            </template>
          </div>
        </div>

        <div class="relative shrink-0 pt-2">
          <button
            v-if="!shouldAutoScroll && currentMessages.length > 0"
            type="button"
            aria-label="Scroll to bottom"
            title="Scroll to bottom"
            class="absolute -top-10 left-1/2 z-20 inline-flex h-8 w-8 -translate-x-1/2 items-center justify-center rounded-full border border-border bg-surface-2/95 text-text-main shadow-md backdrop-blur-xs transition hover:bg-surface-3"
            @click="() => { shouldAutoScroll = true; scrollToBottom('smooth'); }"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-4 w-4">
              <path d="M12 5v14M19 12l-7 7-7-7" />
            </svg>
          </button>

          <div v-if="attachments.length > 0" class="mx-auto mb-2.5 flex w-full max-w-3xl flex-wrap gap-2 px-4">
            <div v-for="attachment in attachments" :key="attachment.id" class="flex items-center gap-2 rounded-full border border-border bg-surface-2 px-3 py-1.5">
              <span class="text-xs text-text-main max-w-[12rem] truncate">{{ attachment.name }}</span>
              <button type="button" class="text-text-muted hover:text-text-main" aria-label="Remove attachment" @click="removeAttachment(attachment.id)">
                <span class="material-symbols-outlined" style="font-size: 15px">close</span>
              </button>
            </div>
          </div>

          <div class="relative mx-auto w-full max-w-3xl px-4 pb-1">
            <div
              v-if="slashMenuOpen"
              role="listbox"
              aria-label="Select model via /models"
              class="absolute bottom-full left-4 right-4 mb-2 z-30 overflow-hidden rounded-[20px] border border-border bg-surface shadow-[var(--lg-shadow)]"
            >
              <div class="flex items-center justify-between border-b border-border px-3.5 py-2.5">
                <div class="flex items-center gap-2">
                  <span class="material-symbols-outlined text-primary" style="font-size: 15px">terminal</span>
                  <span class="text-xs font-semibold text-text-main">Models &amp; Combos</span>
                  <span class="text-[11px] text-text-muted hidden sm:inline">↑↓ pilih · Enter pakai · Esc tutup</span>
                </div>
                <button
                  type="button"
                  class="text-xs font-medium text-primary hover:underline"
                  @click="() => { draft = ''; modelMenuOpen = true; }"
                >
                  Browse all...
                </button>
              </div>
              <div class="max-h-60 overflow-y-auto p-1.5 space-y-1 custom-scrollbar">
                <div v-if="slashModelOptions.length === 0" class="px-3 py-3 text-xs text-text-muted">
                  Tidak ada model yang cocok.
                </div>
                <button
                  v-for="(item, idx) in slashModelOptions"
                  :key="item.id"
                  type="button"
                  role="option"
                  :aria-selected="item.id === activeModelId"
                  :class="`flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2 text-left text-xs transition ${
                    idx === slashActiveIndex
                      ? 'bg-primary/15 text-text-main'
                      : 'text-text-main hover:bg-surface-2'
                  }`"
                  @click="handleSlashSelect(item)"
                >
                  <div class="flex items-center gap-2 min-w-0">
                    <span class="material-symbols-outlined text-text-muted shrink-0" style="font-size: 14px">
                      {{ item.kind === 'combo' ? 'layers' : 'smart_toy' }}
                    </span>
                    <span class="truncate font-medium">{{ item.name }}</span>
                  </div>
                  <div class="flex items-center gap-2 shrink-0">
                    <span class="text-[11px] text-text-muted">{{ item.subtitle }}</span>
                    <span v-if="item.id === activeModelId" class="material-symbols-outlined text-primary" style="font-size: 14px">check</span>
                  </div>
                </button>
              </div>
            </div>

            <div class="flex items-end gap-2 rounded-[22px] border border-border bg-surface-2 px-2.5 py-2 shadow-[var(--lg-shadow)] transition focus-within:border-primary/45">
              <button
                type="button"
                aria-label="Attach image"
                title="Attach image"
                :disabled="!activeModel || loadingData"
                class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-text-muted transition hover:bg-surface-3 hover:text-text-main disabled:cursor-not-allowed disabled:opacity-45"
                @click="fileInputRef?.click()"
              >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-4 w-4">
                  <path d="M12 5v14M5 12h14" />
                </svg>
              </button>
              <input ref="fileInputRef" type="file" accept="image/*" multiple class="hidden" @change="handleAttachFiles" />

              <textarea
                ref="draftInputRef"
                v-model="draft"
                placeholder="Reply"
                rows="1"
                style="height: 22px"
                class="block flex-1 min-w-0 resize-none bg-transparent my-[3px] p-0 text-[14px] leading-[22px] text-text-main/90 outline-none placeholder:text-text-muted custom-scrollbar min-h-[22px] max-h-[132px] overflow-y-auto"
                @input="resizeDraftTextarea"
                @keydown="handleKeyDown"
              />

              <button
                v-if="isSending"
                type="button"
                aria-label="Stop generating"
                title="Stop generating"
                class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-border bg-surface text-text-main transition hover:bg-surface-3"
                @click="handleStop"
              >
                <span class="material-symbols-outlined" style="font-size: 15px">stop</span>
              </button>
              <button
                v-else
                type="button"
                aria-label="Send message"
                title="Kirim pesan"
                :disabled="!canSend"
                :class="`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition ${canSend ? 'bg-primary text-primary-foreground hover:opacity-90' : 'bg-surface-3/60 text-text-muted cursor-not-allowed opacity-60'}`"
                @click="handleSend"
              >
                <span class="material-symbols-outlined" style="font-size: 15px">arrow_upward</span>
              </button>
            </div>

            <div class="mt-2 flex items-center justify-between gap-3 px-1 text-[13px]">
              <p class="min-w-0 truncate text-text-muted/75">
                Model list is filtered from connected providers.
              </p>
              <div class="flex shrink-0 items-center gap-3">
                <button
                  type="button"
                  title="Select model"
                  class="max-w-[180px] truncate font-medium text-text-main transition hover:opacity-80"
                  @click="modelMenuOpen = true"
                >
                  {{ activeModel ? activeModel.name : "No model" }}
                </button>
                <label class="sr-only" for="basic-chat-effort">Reasoning effort</label>
                <div class="group relative inline-flex items-center">
                  <span class="text-text-muted transition group-hover:text-text-main">{{ currentEffortLabel }}</span>
                  <select
                    id="basic-chat-effort"
                    v-model="reasoningEffort"
                    title="Reasoning effort"
                    class="absolute inset-0 h-full w-full cursor-pointer opacity-0"
                  >
                    <option v-for="opt in EFFORT_OPTIONS" :key="opt.value" :value="opt.value">
                      {{ opt.label }}
                    </option>
                  </select>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
</template>
