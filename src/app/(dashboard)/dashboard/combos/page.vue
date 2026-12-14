<!-- ponytail: port visual 1:1 dari 9router combos/page.js. Fetch asal (combos/providers/settings/presets) diganti preview lokal; create/edit/delete/bulk/strategy/capacity-adapter save dibuat visual/no-op lokal (tidak ada fetch, tidak ada sukses palsu). Shared Select/ModelSelectModal/SmartPolicyModal/CapacityBadges belum terport Vue -> dirender lokal setara di file ini. Drag dnd-kit asal diganti tombol move up/down yang sudah ada di asal (handle visual dipertahankan). -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Badge from "@/shared/components/Badge.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";
import { cn } from "@/shared/utils/cn.js";

const VALID_NAME_REGEX = /^[a-zA-Z0-9_.\-]+$/;

const CAPACITY_ADAPTER_CAPS = [
  { key: "vision", label: "Vision", icon: "visibility", desc: "images (png, jpg, webp, …)" },
  { key: "audioInput", label: "Audio", icon: "graphic_eq", desc: "audio input" },
];
const DEFAULT_FALLBACK_MODEL = "oc/mimo-v2.6-flash-free";
const CAPACITY_META = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};

const STRATEGY_OPTIONS = [
  { value: "fallback", label: "Fallback — try in order" },
  { value: "round-robin", label: "Round Robin — rotate" },
  { value: "smart", label: "Smart Router — System One" },
  { value: "fusion", label: "Fusion — panel + judge" },
];

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewCombos = [
  { id: "combo-1", name: "best-coding-combo", models: ["cc/claude-sonnet-4-5", "cx/gpt-5", "gm/gemini-2.5-pro", "oc/mimo-v2.6-flash-free"] },
  { id: "combo-2", name: "fast-combo", models: ["oc/mimo-v2.6-flash-free", "cc/claude-haiku-4-5"] },
  { id: "combo-3", name: "smart-combo", models: ["cc/claude-sonnet-4-5", "cx/gpt-5"] },
  { id: "combo-4", name: "fusion-combo", models: ["cc/claude-sonnet-4-5", "cx/gpt-5", "gm/gemini-2.5-pro"] },
];
const previewProviders = [
  { provider: "anthropic", isActive: true },
  { provider: "openai", isActive: true },
  { provider: "gemini", isActive: true },
  { provider: "opencode", isActive: true },
];
const previewModels = [
  { value: "cc/claude-sonnet-4-5", label: "claude-sonnet-4-5" },
  { value: "cc/claude-opus-4-5", label: "claude-opus-4-5" },
  { value: "cc/claude-haiku-4-5", label: "claude-haiku-4-5" },
  { value: "cx/gpt-5", label: "gpt-5" },
  { value: "cx/gpt-5-mini", label: "gpt-5-mini" },
  { value: "gm/gemini-2.5-pro", label: "gemini-2.5-pro" },
  { value: "gm/gemini-2.5-flash", label: "gemini-2.5-flash" },
  { value: "oc/mimo-v2.6-flash-free", label: "mimo-v2.6-flash-free" },
  { value: "oc/jev-1.13-free", label: "jev-1.13-free" },
];
const previewCapsByFull = {
  "cc/claude-sonnet-4-5": { vision: true, reasoning: true, contextWindow: 200000, maxOutput: 8192 },
  "cc/claude-opus-4-5": { vision: true, reasoning: true, contextWindow: 200000, maxOutput: 32000 },
  "cc/claude-haiku-4-5": { vision: true, reasoning: false, contextWindow: 200000, maxOutput: 8192 },
  "cx/gpt-5": { vision: true, reasoning: true, contextWindow: 400000, maxOutput: 128000 },
  "cx/gpt-5-mini": { vision: true, reasoning: true, contextWindow: 400000, maxOutput: 16384 },
  "gm/gemini-2.5-pro": { vision: true, reasoning: true, contextWindow: 1048576, maxOutput: 65536 },
  "gm/gemini-2.5-flash": { vision: true, reasoning: true, contextWindow: 1048576, maxOutput: 8192 },
  "oc/mimo-v2.6-flash-free": { vision: true, reasoning: true, contextWindow: 262144, maxOutput: 8192 },
  "oc/jev-1.13-free": { vision: false, reasoning: true, contextWindow: 128000, maxOutput: 4096 },
};
const DEFAULT_CAPS = { vision: false, pdf: false, audioInput: false, videoInput: false, imageOutput: false, audioOutput: false, search: false, tools: false, reasoning: false, contextWindow: 128000, maxOutput: 4096 };

function getCaps(fullId) {
  if (!fullId) return { ...DEFAULT_CAPS };
  if (previewCapsByFull[fullId]) return { ...DEFAULT_CAPS, ...previewCapsByFull[fullId] };
  const bare = fullId.includes("/") ? fullId.slice(fullId.indexOf("/") + 1) : fullId;
  const match = Object.keys(previewCapsByFull).find((k) => k.slice(k.indexOf("/") + 1) === bare);
  return match ? { ...DEFAULT_CAPS, ...previewCapsByFull[match] } : { ...DEFAULT_CAPS };
}

function aggregateComboCapabilities(models, comboByName = {}, depth = 0) {
  if (!models?.length || depth > 6) return null;
  const allCaps = models.map((fullId) => {
    if (!fullId.includes("/") && comboByName[fullId]) {
      return aggregateComboCapabilities(comboByName[fullId], comboByName, depth + 1) ?? getCaps(fullId);
    }
    return getCaps(fullId);
  });
  const first = allCaps[0];
  return {
    vision: allCaps.some((c) => c.vision),
    reasoning: first.reasoning,
    contextWindow: Math.min(...allCaps.map((c) => c.contextWindow)),
    maxOutput: Math.max(...allCaps.map((c) => c.maxOutput)),
  };
}

function fmtK(n) {
  if (!n) return "?";
  if (n >= 1000000) {
    const m = n / 1000000;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  return `${Math.round(n / 1000)}k`;
}

const PROVIDER_NOAUTH = { opencode: true };
function resolveProviderId(prefix) {
  const alias = { oc: "opencode", cc: "anthropic", cx: "openai", gm: "gemini" };
  return alias[prefix] || prefix;
}
function getRouterModelStatus(routerModel, activeProviders) {
  const effectiveModel = typeof routerModel === "string" && routerModel.trim() ? routerModel.trim() : "oc/jev-1.13-free";
  const slashIdx = effectiveModel.indexOf("/");
  const prefix = slashIdx !== -1 ? effectiveModel.slice(0, slashIdx) : effectiveModel;
  const providerId = resolveProviderId(prefix);
  if (PROVIDER_NOAUTH[providerId]) return { ready: true, label: "Ready (Free)", providerId };
  const isConnected = (activeProviders || []).some((c) => c.provider === providerId && c.isActive !== false);
  if (isConnected) return { ready: true, label: "Connected", providerId };
  return { ready: false, label: "Not configured", providerId };
}

function getPolicyBadgeLabel(strategy = {}) {
  const policy = strategy.smartPolicy || (strategy.sessionSticky === false ? "per-turn" : "smart");
  if (policy === "strict") return "Strict Lock";
  if (policy === "per-turn") return "Per-Turn";
  if (policy === "custom") {
    const raw = strategy.confidenceThreshold;
    const pct = Math.round((raw || 0.8) * (raw && raw <= 1 ? 100 : 1));
    return `Custom (≥${pct || 80}%)`;
  }
  return "Smart (≥80%)";
}

const combos = ref(previewCombos.map((c) => ({ ...c, models: [...c.models] })));
const activeProviders = ref(previewProviders);
const comboStrategies = ref({
  "smart-combo": { fallbackStrategy: "smart", routerModel: "", smartPolicy: "smart", confidenceThreshold: 0.8 },
  "fusion-combo": { fallbackStrategy: "fusion", judgeModel: "" },
});
const showCreateModal = ref(false);
const editingCombo = ref(null);
const confirmState = ref(null);
const selectedIds = ref([]);
const bulkBusy = ref(false);
const searchQuery = ref("");
const presetLoading = ref(null);
const { copied, copy } = useCopyToClipboard();

// Model picker (lokal setara ModelSelectModal shared)
const picker = ref({ open: false, title: "", context: null, search: "" });
const filteredPickerModels = computed(() => {
  const q = picker.value.search.trim().toLowerCase();
  if (!q) return previewModels;
  return previewModels.filter((m) => m.value.toLowerCase().includes(q));
});

// Smart policy modal (lokal setara SmartPolicyModal shared)
const QUICK_THRESHOLDS = [60, 70, 75, 80, 85, 90];
const policyModal = ref({ open: false, comboName: "", selectedPolicy: "smart", threshold: 80 });
const policies = computed(() => [
  { id: "smart", title: "Smart Switch", badge: "Adaptive ≥80%", badgeVariant: "success", icon: "auto_mode", recommended: true, desc: "Preserves warm prompt cache across turns. Seamlessly switches models if the conversation topic shifts with high confidence (≥80%)." },
  { id: "strict", title: "Strict Lock", badge: "1 Task = 1 Session", badgeVariant: "default", icon: "lock", desc: "Evaluates System One on turn 1, then locks that model for the entire session. Adds +0ms latency and zero extra router calls (100% prompt cache reuse)." },
  { id: "per-turn", title: "Per-Turn", badge: "Dynamic", badgeVariant: "default", icon: "refresh", desc: "Evaluates System One independently on every prompt without session stickiness." },
  { id: "custom", title: "Custom Threshold", badge: `Adaptive ≥${policyModal.value.threshold}%`, badgeVariant: "default", icon: "tune", desc: "Configure your own confidence threshold required to trigger a model switch." },
]);

// Capacity adapter (preview lokal)
function emptyCapEntry() {
  return { enabled: true, roundRobin: false, models: [] };
}
const capacityAdapter = ref({
  vision: { enabled: true, roundRobin: false, models: ["oc/mimo-v2.6-flash-free"] },
  pdf: { ...emptyCapEntry() },
  audioInput: { enabled: true, roundRobin: false, models: [] },
  videoInput: { ...emptyCapEntry() },
});

// Combo form modal (lokal setara ComboFormModal + ModelItem asal)
const form = ref({ name: "", models: [], nameError: "", saving: false });
const editingModelIndex = ref(-1);
const editingModelDraft = ref("");

const selectedCombos = computed(() => combos.value.filter((c) => selectedIds.value.includes(c.id)));
const someSelected = computed(() => selectedIds.value.length > 0);
const normalizedQuery = computed(() => searchQuery.value.trim().toLowerCase());
const filteredCombos = computed(() =>
  normalizedQuery.value
    ? combos.value.filter((c) => String(c.name || "").toLowerCase().includes(normalizedQuery.value) || (c.models || []).some((m) => String(m).toLowerCase().includes(normalizedQuery.value)))
    : combos.value,
);
const allSelected = computed(() => filteredCombos.value.length > 0 && filteredCombos.value.every((c) => selectedIds.value.includes(c.id)));
const comboByName = computed(() => Object.fromEntries(combos.value.map((c) => [c.name, c.models])));

function strategyOf(combo) {
  return comboStrategies.value[combo.name] || {};
}
function currentStrategy(combo) {
  return strategyOf(combo).fallbackStrategy || "fallback";
}
function setStrategyPatch(comboName, patch) {
  comboStrategies.value = { ...comboStrategies.value, [comboName]: { ...(comboStrategies.value[comboName] || {}), ...patch } };
  if (!comboStrategies.value[comboName].fallbackStrategy || comboStrategies.value[comboName].fallbackStrategy === "fallback") {
    const next = { ...comboStrategies.value };
    delete next[comboName];
    comboStrategies.value = next;
  }
}
function capsForModel(model) {
  return comboByName.value[model] ? aggregateComboCapabilities(comboByName.value[model], comboByName.value) : getCaps(model);
}
function comboCapsOf(combo) {
  return aggregateComboCapabilities(combo.models, comboByName.value);
}

function toggleSelect(id) {
  selectedIds.value = selectedIds.value.includes(id) ? selectedIds.value.filter((x) => x !== id) : [...selectedIds.value, id];
}
function toggleSelectAll() {
  selectedIds.value = allSelected.value ? [] : filteredCombos.value.map((c) => c.id);
}
function clearSelection() {
  selectedIds.value = [];
}

function openDeleteConfirm(combo) {
  confirmState.value = {
    title: "Delete Combo",
    message: `Delete combo "${combo.name}"?`,
    confirmText: "Confirm",
    variant: "danger",
    onConfirm: () => {
      confirmState.value = null;
      // ponytail: delete combo non-operasional — tidak ada fetch.
    },
  };
}
function openBulkDeleteConfirm() {
  const count = selectedCombos.value.length;
  confirmState.value = {
    title: "Delete Selected Combos",
    message: `Delete ${count} ${count === 1 ? "selected combo" : "selected combos"}? This cannot be undone.`,
    confirmText: "Delete",
    variant: "danger",
    onConfirm: () => {
      confirmState.value = null;
      // ponytail: bulk delete non-operasional.
    },
  };
}
function onBulkStrategyChange(event) {
  const v = event.target.value;
  if (!v) return;
  for (const combo of selectedCombos.value) {
    if (v === "fallback") {
      const next = { ...comboStrategies.value };
      delete next[combo.name];
      comboStrategies.value = next;
    } else {
      setStrategyPatch(combo.name, { fallbackStrategy: v });
    }
  }
  event.target.value = "";
}

function openPicker(context) {
  const titles = {
    judge: "Select Judge Model",
    router: "Select System One Router Model",
    capVision: "Add Vision Model",
    capAudioInput: "Add Audio Model",
    form: "Add Model to Combo",
  };
  picker.value = { open: true, title: titles[context] || "Select Model", context, search: "" };
}
function pickerAddedValues() {
  const ctx = picker.value.context;
  if (ctx === "judge") {
    const combo = combos.value.find((c) => c.id === pickerComboId.value);
    const judge = combo ? strategyOf(combo).judgeModel || "" : "";
    return judge ? [judge] : [];
  }
  if (ctx === "router") {
    const combo = combos.value.find((c) => c.id === pickerComboId.value);
    const routerModel = combo ? strategyOf(combo).routerModel || "" : "";
    return routerModel ? [routerModel] : [];
  }
  if (typeof ctx === "string" && ctx.startsWith("cap:")) {
    const key = ctx.slice(4);
    return capacityAdapter.value[key]?.models || [];
  }
  if (ctx === "form") return form.value.models;
  return [];
}
const pickerComboId = ref(null);
function isPickerAdded(value) {
  return pickerAddedValues().includes(value);
}
function onPickerSelect(model) {
  const ctx = picker.value.context;
  const value = model?.value;
  if (!value) return;
  if (ctx === "judge") {
    const combo = combos.value.find((c) => c.id === pickerComboId.value);
    if (combo) setStrategyPatch(combo.name, { judgeModel: value });
    picker.value.open = false;
    return;
  }
  if (ctx === "router") {
    const combo = combos.value.find((c) => c.id === pickerComboId.value);
    if (combo) setStrategyPatch(combo.name, { routerModel: value });
    picker.value.open = false;
    return;
  }
  if (typeof ctx === "string" && ctx.startsWith("cap:")) {
    const key = ctx.slice(4);
    const entry = capacityAdapter.value[key] || emptyCapEntry();
    if (!entry.models.includes(value)) {
      capacityAdapter.value = { ...capacityAdapter.value, [key]: { ...entry, models: [...entry.models, value] } };
    }
    return;
  }
  if (ctx === "form" && !form.value.models.includes(value)) {
    form.value.models = [...form.value.models, value];
  }
}
function onPickerDeselect(model) {
  const ctx = picker.value.context;
  const value = model?.value;
  if (typeof ctx === "string" && ctx.startsWith("cap:")) {
    const key = ctx.slice(4);
    const entry = capacityAdapter.value[key] || emptyCapEntry();
    const next = entry.models.filter((m) => m !== value);
    capacityAdapter.value = { ...capacityAdapter.value, [key]: { ...entry, models: next.length === 0 ? [DEFAULT_FALLBACK_MODEL] : next } };
    return;
  }
  if (ctx === "form") form.value.models = form.value.models.filter((m) => m !== value);
}

function openJudgePicker(combo) {
  pickerComboId.value = combo.id;
  openPicker("judge");
}
function openRouterPicker(combo) {
  pickerComboId.value = combo.id;
  openPicker("router");
}

function openPolicyModal(combo) {
  const strategy = strategyOf(combo);
  let initialPolicy = strategy.smartPolicy || (strategy.sessionSticky === false ? "per-turn" : "smart");
  if (initialPolicy.startsWith("smart-switch")) initialPolicy = "smart";
  const raw = strategy.confidenceThreshold ?? 80;
  const parsed = Math.round((raw || 0.8) * (raw <= 1 ? 100 : 1));
  policyModal.value = { open: true, comboName: combo.name, selectedPolicy: initialPolicy, threshold: parsed || 80 };
}
function savePolicy() {
  const finalThreshold = policyModal.value.selectedPolicy === "custom" ? policyModal.value.threshold / 100 : policyModal.value.selectedPolicy === "smart" ? 0.8 : 0;
  setStrategyPatch(policyModal.value.comboName, {
    smartPolicy: policyModal.value.selectedPolicy,
    sessionSticky: policyModal.value.selectedPolicy !== "per-turn",
    confidenceThreshold: finalThreshold,
  });
  policyModal.value.open = false;
  // ponytail: save policy hanya state lokal preview, tidak ada fetch.
}

// Form modal
function openCreateForm() {
  form.value = { name: "", models: [], nameError: "", saving: false };
  editingModelIndex.value = -1;
  editingCombo.value = null;
  showCreateModal.value = true;
}
function openEditForm(combo) {
  form.value = { name: combo?.name || "", models: [...(combo?.models || [])], nameError: "", saving: false };
  editingModelIndex.value = -1;
  editingCombo.value = combo;
}
function validateName(value) {
  if (!value.trim()) {
    form.value.nameError = "Name is required";
    return false;
  }
  if (!VALID_NAME_REGEX.test(value)) {
    form.value.nameError = "Only letters, numbers, -, _ and . allowed";
    return false;
  }
  form.value.nameError = "";
  return true;
}
function onNameChange(value) {
  form.value.name = value;
  if (value) validateName(value);
  else form.value.nameError = "";
}
function formMoveUp(index) {
  if (index === 0) return;
  const next = [...form.value.models];
  [next[index - 1], next[index]] = [next[index], next[index - 1]];
  form.value.models = next;
}
function formMoveDown(index) {
  if (index === form.value.models.length - 1) return;
  const next = [...form.value.models];
  [next[index], next[index + 1]] = [next[index + 1], next[index]];
  form.value.models = next;
}
function formRemove(index) {
  form.value.models = form.value.models.filter((_, i) => i !== index);
}
function startEditModel(index) {
  editingModelIndex.value = index;
  editingModelDraft.value = form.value.models[index];
}
function commitEditModel(index) {
  const trimmed = editingModelDraft.value.trim();
  if (trimmed && trimmed !== form.value.models[index]) {
    const next = [...form.value.models];
    next[index] = trimmed;
    form.value.models = next;
  }
  editingModelIndex.value = -1;
}
function cancelEditModel() {
  editingModelIndex.value = -1;
}
function handleFormSave() {
  if (!validateName(form.value.name)) return;
  // ponytail: create/update combo non-operasional — tidak ada fetch, preview tidak diubah.
  editingCombo.value = null;
  showCreateModal.value = false;
}
function closeForm() {
  editingCombo.value = null;
  showCreateModal.value = false;
}

// Capacity adapter helpers
function capPatch(key, patch) {
  const entry = capacityAdapter.value[key] || emptyCapEntry();
  capacityAdapter.value = { ...capacityAdapter.value, [key]: { ...entry, ...patch } };
}
function capModels(key) {
  return capacityAdapter.value[key]?.models || [];
}
function capEnabled(key) {
  return (capacityAdapter.value[key] || emptyCapEntry()).enabled;
}
function capRoundRobin(key) {
  return (capacityAdapter.value[key] || emptyCapEntry()).roundRobin;
}
function capMove(key, index, delta) {
  const models = [...capModels(key)];
  const target = index + delta;
  if (target < 0 || target >= models.length) return;
  [models[index], models[target]] = [models[target], models[index]];
  capPatch(key, { models });
}
function capRemove(key, index) {
  const next = capModels(key).filter((_, i) => i !== index);
  capPatch(key, { models: next.length === 0 ? [DEFAULT_FALLBACK_MODEL] : next });
}
function capAddModel(key) {
  pickerComboId.value = null;
  openPicker(`cap:${key}`);
}
</script>

<template>
  <div class="flex min-w-0 flex-col gap-6 px-1 sm:px-0">
    <!-- Header -->
    <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div class="min-w-0">
        <p class="text-sm text-text-muted">Group models under one name, then pick a strategy per combo.</p>
        <details class="relative mt-2">
          <summary class="inline-flex cursor-pointer list-none items-center gap-1 rounded-full px-2 py-1 text-xs text-text-muted transition-colors hover:bg-surface-2 hover:text-text-main marker:content-none">
            <span class="material-symbols-outlined text-[14px]">info</span>
            Strategy guide
          </summary>
          <div class="absolute left-0 top-full z-50 mt-2 w-[min(22rem,calc(100vw-2rem))] rounded-[14px] border border-border bg-surface p-3 text-xs leading-relaxed shadow-[var(--lg-shadow)]">
            <dl class="flex flex-col gap-2 text-text-muted">
              <div><dt class="font-semibold text-text-main">Fallback</dt><dd>Tries models in order; next on failure.</dd></div>
              <div><dt class="font-semibold text-text-main">Round Robin</dt><dd>Rotates models across requests.</dd></div>
              <div><dt class="font-semibold text-text-main">Smart Router</dt><dd>Picks the best model first; Smart Switch, Strict Lock and Per-Turn preserve cache.</dd></div>
              <div><dt class="font-semibold text-text-main">Fusion</dt><dd>All models in parallel plus a judge; best quality, highest cost.</dd></div>
            </dl>
          </div>
        </details>
        <p class="hidden text-xs text-text-muted mt-3 max-w-2xl">
          <span class="font-medium text-text-main">Cursor / Claude Default</span> create combos named exactly like those clients' model IDs (e.g. <code class="font-mono">composer-2.5</code>, <code class="font-mono">opus</code>), seeded with the matching <code class="font-mono">cu/…</code> or <code class="font-mono">cc/…</code> route so traffic can hit 9router without the prefix.
          Note: Cursor IDE itself often blocks built-in Composer / Grok from Override OpenAI Base URL ("model does not support custom API"); add them via Cursor's <span class="font-medium text-text-main">Add Custom Model</span> using the combo name, or pick a model Cursor allows through the custom endpoint.
        </p>
      </div>
      <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center">
        <div class="relative w-full sm:w-64">
          <span class="material-symbols-outlined pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-[18px] text-text-muted">search</span>
          <input
            v-model="searchQuery"
            type="text"
            placeholder="Search combos…"
            aria-label="Search combos"
            class="h-9 w-full rounded-full pl-9 pr-9 text-sm text-text-main lg-inset transition-all duration-150 ease-out placeholder:text-text-muted/70 focus:border-brand-500/40 focus:outline-none focus:ring-2 focus:ring-brand-500/30"
          />
          <button
            v-if="searchQuery"
            type="button"
            aria-label="Clear search"
            class="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-text-muted transition-colors hover:text-text-main"
            @click="searchQuery = ''"
          >
            <span class="material-symbols-outlined text-[16px]">close</span>
          </button>
        </div>
        <Button icon="add" class-name="w-full sm:w-64 whitespace-nowrap" @click="openCreateForm">Create Combo</Button>
        <div class="hidden">
          <Button variant="secondary" size="sm" icon="edit_note" :loading="presetLoading === 'cursor'" :disabled="!!presetLoading" class-name="w-full whitespace-nowrap">Cursor Default</Button>
          <Button variant="secondary" size="sm" icon="smart_toy" :loading="presetLoading === 'claude'" :disabled="!!presetLoading" class-name="w-full whitespace-nowrap">Claude Default</Button>
        </div>
      </div>
    </div>

    <!-- Combos List -->
    <Card v-if="combos.length === 0">
      <div class="text-center py-12">
        <div class="inline-flex items-center justify-center w-16 h-16 rounded-full bg-primary/10 text-primary mb-4">
          <span class="material-symbols-outlined text-[32px]">layers</span>
        </div>
        <p class="text-text-main font-medium mb-1">No combos yet</p>
        <p class="text-sm text-text-muted mb-4">Create model combos with fallback support</p>
        <Button icon="add" class-name="w-full sm:w-auto" @click="openCreateForm">Create Combo</Button>
      </div>
    </Card>

    <div v-else class="flex flex-col gap-3">
      <!-- Selection toolbar -->
      <div class="flex min-w-0 flex-col gap-2 rounded-lg border border-black/5 bg-black/[0.015] px-3 py-2 dark:border-white/5 dark:bg-white/[0.02] sm:flex-row sm:items-center sm:justify-between">
        <label class="flex cursor-pointer items-center gap-2 text-xs text-text-muted hover:text-primary select-none">
          <input
            type="checkbox"
            :checked="allSelected"
            :ref="(el) => { if (el) el.indeterminate = someSelected && !allSelected; }"
            class="h-3.5 w-3.5 rounded border-gray-300 text-primary focus:ring-primary"
            @change="toggleSelectAll"
          />
          <span v-if="someSelected">{{ selectedIds.length }} selected</span>
          <span v-else>Select all ({{ filteredCombos.length }})</span>
        </label>
        <div class="flex min-w-0 flex-wrap items-center gap-2">
          <span v-if="normalizedQuery" class="text-xs text-text-muted">Showing {{ filteredCombos.length }}/{{ combos.length }}</span>
          <template v-if="someSelected">
            <div class="w-full min-w-[160px] sm:w-[200px]">
              <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
              <select
                value=""
                :disabled="bulkBusy"
                class="w-full py-1.5 px-3.5 pr-10 text-xs text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed"
                @change="onBulkStrategyChange"
              >
                <option value="" disabled>Set strategy…</option>
                <option v-for="o in STRATEGY_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
              </select>
            </div>
            <Button size="sm" variant="danger" icon="delete" :disabled="bulkBusy" :loading="bulkBusy" class-name="whitespace-nowrap" @click="openBulkDeleteConfirm">
              Delete ({{ selectedIds.length }})
            </Button>
            <Button size="sm" variant="ghost" :disabled="bulkBusy" @click="clearSelection">Clear</Button>
          </template>
        </div>
      </div>

      <div class="flex flex-col gap-3">
        <Card v-if="filteredCombos.length === 0">
          <div class="text-center py-10">
            <p class="text-text-main font-medium mb-1">No combos match “{{ searchQuery.trim() }}”</p>
            <p class="text-sm text-text-muted mb-4">Try a shorter query, or clear the search to see all {{ combos.length }} combos.</p>
            <Button variant="secondary" @click="searchQuery = ''">Clear search</Button>
          </div>
        </Card>

        <!-- ComboCard (render inline setara komponen asal) -->
        <Card
          v-for="combo in filteredCombos"
          :key="combo.id"
          padding="sm"
          :class-name="`group ${selectedIds.includes(combo.id) ? 'ring-1 ring-primary/40 bg-primary/[0.03]' : ''}`"
        >
          <div class="flex min-w-0 flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div class="flex min-w-0 flex-1 items-start gap-3 sm:items-center">
              <label class="flex shrink-0 items-center pt-1 sm:pt-0 cursor-pointer" title="Select combo">
                <input
                  type="checkbox"
                  :checked="selectedIds.includes(combo.id)"
                  :aria-label="`Select ${combo.name}`"
                  class="h-4 w-4 rounded border-gray-300 text-primary focus:ring-primary"
                  @click.stop
                  @change="toggleSelect(combo.id)"
                />
              </label>
              <div class="size-8 rounded-lg bg-primary/10 flex items-center justify-center shrink-0">
                <span class="material-symbols-outlined text-primary text-[18px]">layers</span>
              </div>
              <div class="min-w-0 flex-1">
                <code class="block truncate font-mono text-sm font-medium">{{ combo.name }}</code>
                <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1">
                  <span v-if="combo.models.length === 0" class="text-xs text-text-muted italic">No models</span>
                  <code
                    v-for="(model, index) in combo.models.slice(0, 3)"
                    :key="index"
                    class="inline-flex items-center gap-1 rounded bg-black/5 px-1.5 py-0.5 font-mono text-xs text-text-muted dark:bg-white/5"
                  >
                    <span>{{ model }}</span>
                    <!-- ponytail: CapacityBadges shared belum terport — badge ikon lokal setara. -->
                    <span v-if="capsForModel(model)" class="inline-flex items-center gap-0.5">
                      <span
                        v-for="capKey in Object.keys(CAPACITY_META).filter((k) => capsForModel(model)[k])"
                        :key="capKey"
                        :title="`${CAPACITY_META[capKey].label} — ${CAPACITY_META[capKey].desc}`"
                        :aria-label="`${CAPACITY_META[capKey].label} — ${CAPACITY_META[capKey].desc}`"
                        :class="['material-symbols-outlined leading-none cursor-help', CAPACITY_META[capKey].color]"
                        style="font-size: 16px"
                      >{{ CAPACITY_META[capKey].icon }}</span>
                    </span>
                  </code>
                  <span v-if="combo.models.length > 3" class="text-[10px] text-text-muted">+{{ combo.models.length - 3 }} more</span>
                </div>
                <div v-if="comboCapsOf(combo)" class="mt-1 flex items-center gap-2 text-[10px] text-text-muted">
                  <span>ctx {{ fmtK(comboCapsOf(combo).contextWindow) }}</span>
                  <span class="opacity-40">·</span>
                  <span>max {{ fmtK(comboCapsOf(combo).maxOutput) }}</span>
                </div>

                <div v-if="currentStrategy(combo) === 'fusion'" class="mt-2 flex min-w-0 flex-wrap items-center gap-1.5">
                  <span class="text-[11px] font-medium text-text-muted">Judge</span>
                  <button
                    type="button"
                    class="inline-flex max-w-full items-center gap-1 rounded border border-dashed border-primary/40 px-1.5 py-0.5 font-mono text-[11px] text-primary hover:border-primary hover:bg-primary/5 transition-colors"
                    title="Pick the model that fuses panel answers"
                    @click="openJudgePicker(combo)"
                  >
                    <span class="material-symbols-outlined text-[13px]">gavel</span>
                    <span class="truncate">{{ strategyOf(combo).judgeModel || `Auto — ${combo.models[0] || 'first model'}` }}</span>
                  </button>
                  <button
                    v-if="strategyOf(combo).judgeModel"
                    type="button"
                    class="p-0.5 rounded text-text-muted hover:text-red-500 hover:bg-red-500/10 transition-colors"
                    title="Reset judge to Auto"
                    @click="setStrategyPatch(combo.name, { judgeModel: '' })"
                  >
                    <span class="material-symbols-outlined text-[13px]">close</span>
                  </button>
                </div>

                <div v-if="currentStrategy(combo) === 'smart'" class="mt-2 flex min-w-0 flex-wrap items-center gap-1.5">
                  <span class="text-[11px] font-medium text-text-muted">Router</span>
                  <button
                    type="button"
                    class="inline-flex max-w-full items-center gap-1 rounded border border-dashed border-primary/40 px-1.5 py-0.5 font-mono text-[11px] text-primary hover:border-primary hover:bg-primary/5 transition-colors"
                    title="Pick the System One model that decides model routing"
                    @click="openRouterPicker(combo)"
                  >
                    <span class="material-symbols-outlined text-[13px]">psychology</span>
                    <span class="truncate">{{ strategyOf(combo).routerModel || 'Auto — oc/jev-1.13-free' }}</span>
                  </button>
                  <Badge v-if="getRouterModelStatus(strategyOf(combo).routerModel, activeProviders).ready" variant="success" size="sm" dot>
                    {{ getRouterModelStatus(strategyOf(combo).routerModel, activeProviders).label }}
                  </Badge>
                  <span v-else class="inline-flex items-center gap-1">
                    <Badge variant="error" size="sm" dot>{{ getRouterModelStatus(strategyOf(combo).routerModel, activeProviders).label }}</Badge>
                    <a :href="`/dashboard/media-providers/systemone/${getRouterModelStatus(strategyOf(combo).routerModel, activeProviders).providerId}`" class="text-[10px] text-primary hover:underline font-medium" title="Configure in Media Providers">Configure</a>
                  </span>
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 rounded border border-border/70 bg-black/[0.02] dark:bg-white/[0.02] px-2 py-0.5 text-[11px] text-text-main hover:border-primary/50 hover:bg-primary/5 transition-colors"
                    title="Configure routing policy and prompt cache retention"
                    @click="openPolicyModal(combo)"
                  >
                    <span class="material-symbols-outlined text-[13px] text-text-muted">tune</span>
                    <span class="font-medium">{{ getPolicyBadgeLabel(strategyOf(combo)) }}</span>
                  </button>
                  <button
                    v-if="strategyOf(combo).routerModel"
                    type="button"
                    class="p-0.5 rounded text-text-muted hover:text-red-500 hover:bg-red-500/10 transition-colors"
                    title="Reset router to Auto"
                    @click="setStrategyPatch(combo.name, { routerModel: '' })"
                  >
                    <span class="material-symbols-outlined text-[13px]">close</span>
                  </button>
                </div>
              </div>
            </div>

            <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center sm:gap-3 sm:shrink-0">
              <div class="w-full sm:w-[200px]">
                <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
                <select
                  :value="currentStrategy(combo)"
                  class="w-full py-1.5 px-3.5 pr-10 text-xs text-text-main lg-inset rounded-[14px] appearance-none focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 focus:bg-white/55 dark:focus:bg-white/8 transition-all duration-200 disabled:opacity-50 disabled:cursor-not-allowed"
                  @change="setStrategyPatch(combo.name, { fallbackStrategy: $event.target.value })"
                >
                  <option v-for="o in STRATEGY_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
                </select>
              </div>
              <div class="grid grid-cols-3 gap-1 sm:flex">
                <button
                  type="button"
                  class="flex flex-col items-center rounded px-2 py-1 text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
                  title="Copy combo name"
                  @click.stop="copy(combo.name, `combo-${combo.id}`)"
                >
                  <span class="material-symbols-outlined text-[18px]">{{ copied === `combo-${combo.id}` ? 'check' : 'content_copy' }}</span>
                  <span class="text-[10px] leading-tight">Copy</span>
                </button>
                <button
                  type="button"
                  class="flex flex-col items-center rounded px-2 py-1 text-text-muted transition-colors hover:bg-black/5 hover:text-primary dark:hover:bg-white/5"
                  title="Edit"
                  @click="openEditForm(combo)"
                >
                  <span class="material-symbols-outlined text-[18px]">edit</span>
                  <span class="text-[10px] leading-tight">Edit</span>
                </button>
                <button
                  type="button"
                  class="flex flex-col items-center rounded px-2 py-1 text-red-500 transition-colors hover:bg-red-500/10"
                  title="Delete"
                  @click="openDeleteConfirm(combo)"
                >
                  <span class="material-symbols-outlined text-[18px]">delete</span>
                  <span class="text-[10px] leading-tight">Delete</span>
                </button>
              </div>
            </div>
          </div>
        </Card>
      </div>
    </div>

    <!-- Capacity Adapter -->
    <div class="flex flex-col gap-3">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div class="min-w-0">
          <p class="text-sm font-medium">Vision Adapter</p>
          <p class="text-xs text-text-muted mt-0.5">Your model can't read image/audio? Auto-switches to a model in the pool below.</p>
        </div>
      </div>
      <div class="flex flex-col gap-4">
        <Card v-for="cap in CAPACITY_ADAPTER_CAPS" :key="cap.key" padding="sm" :class-name="`group ${!capEnabled(cap.key) ? 'opacity-50' : ''}`">
          <div class="flex min-w-0 flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div class="flex min-w-0 flex-1 items-start gap-2.5 sm:items-center">
              <Toggle :checked="capEnabled(cap.key)" :aria-label="`Enable ${cap.label} adapter`" @change="capPatch(cap.key, { enabled: $event })" />
              <div class="size-8 rounded-lg bg-primary/10 flex items-center justify-center shrink-0">
                <span class="material-symbols-outlined text-primary text-[18px]">{{ cap.icon }}</span>
              </div>
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <code class="font-mono text-sm font-medium">{{ cap.label }}</code>
                  <span class="text-[10px] text-text-muted">— {{ cap.desc }}</span>
                </div>
              </div>
            </div>
            <div class="flex w-full flex-col gap-2 sm:w-auto sm:flex-row sm:items-center sm:gap-3 sm:shrink-0">
              <label class="flex items-center gap-1.5 text-xs text-text-muted cursor-pointer select-none">
                <Toggle :checked="capRoundRobin(cap.key)" :disabled="!capEnabled(cap.key)" :aria-label="`Round-robin ${cap.label} adapter`" @change="capPatch(cap.key, { roundRobin: $event })" />
                <span>Round</span>
              </label>
              <Button icon="add" variant="ghost" size="sm" :disabled="!capEnabled(cap.key)" :title="`Add ${cap.label} model`" @click="capAddModel(cap.key)">Add Model</Button>
            </div>
          </div>

          <div v-if="capModels(cap.key).length === 0" class="mt-3 py-2 text-center text-xs text-text-muted italic">
            No models in pool (will fallback to {{ DEFAULT_FALLBACK_MODEL }})
          </div>
          <div v-else class="mt-3 overflow-hidden rounded-lg border border-border/50">
            <table class="w-full text-left text-xs">
              <thead>
                <tr class="border-b border-border/40 bg-black/[0.02] text-text-muted dark:bg-white/[0.02]">
                  <th class="w-12 px-3 py-1.5 font-medium text-center">#</th>
                  <th class="px-3 py-1.5 font-medium">Model</th>
                  <th class="w-24 px-3 py-1.5 font-medium text-center">Order</th>
                  <th class="w-12 px-3 py-1.5 font-medium text-right" />
                </tr>
              </thead>
              <tbody class="divide-y divide-border/30 font-mono">
                <tr v-for="(model, index) in capModels(cap.key)" :key="`${model}-${index}`" class="hover:bg-black/[0.02] dark:hover:bg-white/[0.02] transition-colors">
                  <td class="px-3 py-2 text-center text-text-muted text-[11px] font-sans">#{{ index + 1 }}</td>
                  <td class="px-3 py-2 text-text-main">
                    <div class="flex items-center gap-1.5 flex-wrap">
                      <span class="truncate">{{ model }}</span>
                      <span v-if="getCaps(model)" class="inline-flex items-center gap-0.5">
                        <span
                          v-for="capKey in Object.keys(CAPACITY_META).filter((k) => getCaps(model)[k])"
                          :key="capKey"
                          :title="`${CAPACITY_META[capKey].label} — ${CAPACITY_META[capKey].desc}`"
                          :class="['material-symbols-outlined leading-none cursor-help', CAPACITY_META[capKey].color]"
                          style="font-size: 16px"
                        >{{ CAPACITY_META[capKey].icon }}</span>
                      </span>
                      <span v-if="model === DEFAULT_FALLBACK_MODEL" class="rounded bg-emerald-500/10 px-1.5 py-0.5 font-sans text-[10px] font-medium text-emerald-700 dark:text-emerald-400">free default</span>
                    </div>
                  </td>
                  <td class="px-3 py-2 text-center">
                    <div class="inline-flex items-center gap-1">
                      <button
                        type="button"
                        :disabled="!capEnabled(cap.key) || index === 0"
                        :class="['p-1 rounded transition-colors', (!capEnabled(cap.key) || index === 0) ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5']"
                        title="Move up"
                        @click="capMove(cap.key, index, -1)"
                      ><span class="material-symbols-outlined text-[16px] leading-none">arrow_upward</span></button>
                      <button
                        type="button"
                        :disabled="!capEnabled(cap.key) || index === capModels(cap.key).length - 1"
                        :class="['p-1 rounded transition-colors', (!capEnabled(cap.key) || index === capModels(cap.key).length - 1) ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5']"
                        title="Move down"
                        @click="capMove(cap.key, index, 1)"
                      ><span class="material-symbols-outlined text-[16px] leading-none">arrow_downward</span></button>
                    </div>
                  </td>
                  <td class="px-3 py-2 text-right">
                    <button
                      type="button"
                      :disabled="!capEnabled(cap.key)"
                      :class="['p-1 rounded transition-colors', !capEnabled(cap.key) ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-red-500 hover:bg-red-500/10']"
                      title="Remove model"
                      @click="capRemove(cap.key, index)"
                    ><span class="material-symbols-outlined text-[16px] leading-none">close</span></button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </Card>
      </div>
    </div>

    <!-- Create/Edit Combo Modal (lokal setara ComboFormModal asal) -->
    <Modal
      :is-open="showCreateModal || !!editingCombo"
      :title="editingCombo ? 'Edit Combo' : 'Create Combo'"
      @close="closeForm"
    >
      <div class="flex flex-col gap-3">
        <div>
          <Input
            label="Combo Name"
            :model-value="form.name"
            placeholder="my-combo"
            :error="form.nameError || undefined"
            @input="onNameChange($event.target.value)"
          />
          <p class="text-[10px] text-text-muted mt-0.5">Only letters, numbers, -, _ and . allowed</p>
        </div>

        <div>
          <label class="text-sm font-medium mb-1.5 block">Models</label>
          <div v-if="form.models.length === 0" class="text-center py-4 border border-dashed border-black/10 dark:border-white/10 rounded-lg bg-black/[0.01] dark:bg-white/[0.01]">
            <span class="material-symbols-outlined text-text-muted text-xl mb-1">layers</span>
            <p class="text-xs text-text-muted">No models added yet</p>
          </div>
          <div v-else class="flex max-h-[55vh] min-w-0 flex-col gap-1 overflow-y-auto sm:max-h-[350px]">
            <div
              v-for="(model, index) in form.models"
              :key="`item-${index}`"
              class="group flex min-w-0 items-center gap-1.5 rounded-md px-2 py-1 bg-black/[0.02] hover:bg-black/[0.04] dark:bg-white/[0.02] dark:hover:bg-white/[0.04] transition-colors"
            >
              <button type="button" class="cursor-grab touch-none p-0.5 rounded text-text-muted hover:text-primary active:cursor-grabbing shrink-0" title="Drag to reorder">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><circle cx="9" cy="4" r="2" /><circle cx="15" cy="4" r="2" /><circle cx="9" cy="12" r="2" /><circle cx="15" cy="12" r="2" /><circle cx="9" cy="20" r="2" /><circle cx="15" cy="20" r="2" /></svg>
              </button>
              <span class="text-[10px] font-medium text-text-muted w-3 text-center shrink-0">{{ index + 1 }}</span>
              <input
                v-if="editingModelIndex === index"
                v-model="editingModelDraft"
                autofocus
                class="min-w-0 flex-1 rounded border border-primary/40 bg-white px-1.5 py-0.5 font-mono text-xs text-text-main outline-none dark:bg-black/20"
                @blur="commitEditModel(index)"
                @keydown.enter="commitEditModel(index)"
                @keydown.esc="cancelEditModel"
              />
              <div
                v-else
                class="min-w-0 flex-1 cursor-text truncate rounded px-1.5 py-0.5 font-mono text-xs text-text-main hover:bg-black/5 dark:hover:bg-white/5"
                title="Click to edit"
                @click="startEditModel(index)"
              >{{ model }}</div>
              <div class="flex shrink-0 items-center gap-0.5">
                <button type="button" :disabled="index === 0" :class="['p-0.5 rounded', index === 0 ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5']" title="Move up" @click="formMoveUp(index)">
                  <span class="material-symbols-outlined text-[12px]">arrow_upward</span>
                </button>
                <button type="button" :disabled="index === form.models.length - 1" :class="['p-0.5 rounded', index === form.models.length - 1 ? 'text-text-muted/20 cursor-not-allowed' : 'text-text-muted hover:text-primary hover:bg-black/5 dark:hover:bg-white/5']" title="Move down" @click="formMoveDown(index)">
                  <span class="material-symbols-outlined text-[12px]">arrow_downward</span>
                </button>
              </div>
              <button type="button" class="p-0.5 hover:bg-red-500/10 rounded text-text-muted hover:text-red-500 transition-all" title="Remove" @click="formRemove(index)">
                <span class="material-symbols-outlined text-[12px]">close</span>
              </button>
            </div>
          </div>

          <button
            type="button"
            class="w-full mt-2 py-2 border border-dashed border-black/10 dark:border-white/10 rounded-lg text-xs text-primary font-medium hover:text-primary hover:border-primary/50 transition-colors flex items-center justify-center gap-1"
            @click="() => { pickerComboId = null; openPicker('form'); }"
          >
            <span class="material-symbols-outlined text-[16px]">add</span>
            Add Model
          </button>
        </div>

        <div class="flex flex-col gap-2 pt-1 sm:flex-row">
          <Button variant="ghost" full-width size="sm" @click="closeForm">Cancel</Button>
          <Button full-width size="sm" :disabled="!form.name.trim() || !!form.nameError || form.saving" @click="handleFormSave">
            {{ form.saving ? 'Saving...' : editingCombo ? 'Save' : 'Create' }}
          </Button>
        </div>
      </div>
    </Modal>

    <!-- Model picker (lokal setara ModelSelectModal shared) -->
    <Modal :is-open="picker.open" :title="picker.title" size="lg" @close="picker.open = false">
      <div class="flex flex-col gap-3">
        <Input v-model="picker.search" placeholder="Search models…" icon="search" aria-label="Search models" />
        <div class="flex flex-col gap-1 max-h-[50vh] overflow-y-auto">
          <div v-for="model in filteredPickerModels" :key="model.value" class="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5 hover:bg-black/[0.03] dark:hover:bg-white/[0.05]">
            <span class="font-mono text-sm text-text-main truncate">{{ model.value }}</span>
            <Button v-if="isPickerAdded(model.value)" size="sm" variant="secondary" @click="onPickerDeselect(model)">Remove</Button>
            <Button v-else size="sm" variant="ghost" @click="onPickerSelect(model)">Add</Button>
          </div>
          <p v-if="filteredPickerModels.length === 0" class="text-sm text-text-muted text-center py-4">No models match your search.</p>
        </div>
        <div class="flex justify-end">
          <Button variant="ghost" @click="picker.open = false">Close</Button>
        </div>
      </div>
    </Modal>

    <!-- Smart Policy Modal (lokal setara SmartPolicyModal shared) -->
    <Modal :is-open="policyModal.open" :title="`Router Policy — ${policyModal.comboName || 'Combo'}`" size="lg" @close="policyModal.open = false">
      <div class="flex flex-col gap-4">
        <p class="text-xs text-text-muted">Choose how the System One router manages model selection across conversation turns:</p>
        <div class="flex flex-col gap-2.5">
          <div
            v-for="p in policies"
            :key="p.id"
            role="radio"
            :aria-checked="policyModal.selectedPolicy === p.id"
            tabindex="0"
            :class="cn(
              'relative flex flex-col rounded-[14px] border p-3 cursor-pointer transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40',
              policyModal.selectedPolicy === p.id
                ? 'border-brand-500 bg-brand-500/5'
                : 'border-border/60 hover:border-border hover:bg-black/[0.01] dark:hover:bg-white/[0.01]',
            )"
            @click="policyModal.selectedPolicy = p.id"
            @keydown.enter.prevent="policyModal.selectedPolicy = p.id"
            @keydown.space.prevent="policyModal.selectedPolicy = p.id"
          >
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span :class="cn('size-4 rounded-full border flex items-center justify-center shrink-0 transition-all', policyModal.selectedPolicy === p.id ? 'border-brand-500 bg-brand-500/10 text-primary' : 'border-border-subtle bg-surface')">
                  <span v-if="policyModal.selectedPolicy === p.id" class="size-1.5 rounded-full bg-brand-500" />
                </span>
                <span class="size-5 rounded flex items-center justify-center shrink-0 text-text-muted">
                  <span class="material-symbols-outlined text-[15px] leading-none select-none inline-block">{{ p.icon }}</span>
                </span>
                <span class="text-sm font-medium text-text-main">{{ p.title }}</span>
                <span v-if="p.recommended" class="text-[10px] uppercase tracking-wide font-semibold text-primary bg-brand-500/10 px-1.5 py-0.5 rounded">Recommended</span>
              </div>
              <Badge :variant="p.badgeVariant" size="sm">{{ p.badge }}</Badge>
            </div>
            <p class="text-xs text-text-muted mt-1.5 pl-6 leading-relaxed">{{ p.desc }}</p>
            <div v-if="p.id === 'custom' && policyModal.selectedPolicy === 'custom'" class="mt-3 pl-6 pt-3 border-t border-border/40 flex flex-col gap-2.5" @click.stop>
              <div class="flex items-center justify-between text-xs">
                <span class="font-medium text-text-muted">Switch Confidence Threshold:</span>
                <span class="font-mono font-semibold text-primary text-sm">{{ policyModal.threshold }}%</span>
              </div>
              <input
                v-model.number="policyModal.threshold"
                type="range"
                aria-label="Switch confidence threshold"
                min="50"
                max="95"
                step="1"
                class="w-full accent-primary cursor-pointer h-1.5 bg-black/10 dark:bg-white/10 rounded-lg appearance-none"
              />
              <div class="flex items-center gap-1.5 pt-1">
                <span class="text-[10px] text-text-muted mr-1">Presets:</span>
                <button
                  v-for="pct in QUICK_THRESHOLDS"
                  :key="pct"
                  type="button"
                  :class="cn('px-2 py-0.5 rounded text-[11px] font-mono transition-colors', policyModal.threshold === pct ? 'bg-brand-500/10 text-primary font-semibold' : 'bg-black/5 dark:bg-white/5 text-text-muted hover:text-text-main')"
                  @click="policyModal.threshold = pct"
                >{{ pct }}%</button>
              </div>
            </div>
          </div>
        </div>
        <div class="rounded-xl border border-brand-500/20 bg-brand-500/[0.03] p-3 text-xs flex items-start gap-2.5">
          <span class="material-symbols-outlined text-primary text-[18px] shrink-0 mt-0.5">bolt</span>
          <div class="text-text-muted leading-relaxed">
            <span class="font-medium text-text-main">Prompt Cache Benefits: </span>
            Retaining the same model across session turns keeps upstream prompt caches warm,
            reducing input token costs by up to <strong class="text-text-main">90%</strong> and
            cutting latency in half (Claude Prompt Cache, DeepSeek KV-cache, Gemini Implicit Cache).
          </div>
        </div>
        <div class="flex items-center justify-end gap-2 pt-2 border-t border-border/40">
          <Button variant="ghost" size="sm" @click="policyModal.open = false">Cancel</Button>
          <Button size="sm" @click="savePolicy">Save Policy</Button>
        </div>
      </div>
    </Modal>

    <ConfirmModal
      :is-open="!!confirmState"
      :title="confirmState?.title || 'Confirm'"
      :message="confirmState?.message"
      :confirm-text="confirmState?.confirmText || 'Confirm'"
      :variant="confirmState?.variant || 'danger'"
      :loading="!!confirmState?.loading"
      @close="() => { if (!confirmState?.loading) confirmState = null; }"
      @confirm="confirmState?.onConfirm?.()"
    />
  </div>
</template>
