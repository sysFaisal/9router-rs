<!-- ponytail: port 1:1 dari 9router src/shared/components/ModelSelectModal.js. Semua pemuatan katalog asal via API diganti props opsional (combos, providerNodes, customModels, disabledModels, liveModels, modelCaps); grouping model memakai buildModelGroups dari selectableModels yang sudah terport. -->
<script setup>
import { computed, getCurrentInstance, onMounted, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import CapacityBadges from "@/shared/components/CapacityBadges.vue";
import { AI_PROVIDERS, catalogVersion, loadProviderCatalog } from "@/shared/constants/providers.js";
import { PROVIDER_MODELS, loadProviderModels, modelsVersion } from "@/shared/constants/models.js";
import { LIVE_CATALOG_PROVIDERS, buildModelGroups } from "@/shared/utils/selectableModels.js";
import { parseSearchQuery, matchesSearch } from "@/shared/utils/modelSearchFilter.js";
import { translate } from "@/i18n/runtime.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  selectedModel: { type: String, default: undefined },
  activeProviders: { type: Array, default: () => [] },
  title: { type: String, default: "Select Model" },
  size: { type: String, default: "lg" },
  modelAliases: { type: Object, default: () => ({}) },
  kindFilter: { type: String, default: null },
  capFilter: { type: String, default: null },
  addedModelValues: { type: Array, default: () => [] },
  closeOnSelect: { type: Boolean, default: true },
  allowProviderWildcard: { type: Boolean, default: false },
  // ponytail: data yang asal memuat sendiri dari API diganti props opsional; bila prop tidak diisi pemanggil (mis. dari CLI tools), modal tetap memuat sendiri seperti 9router.
  combos: { type: Array, default: null },
  providerNodes: { type: Array, default: () => [] },
  customModels: { type: Array, default: () => [] },
  disabledModels: { type: Object, default: () => ({}) },
  liveModels: { type: Object, default: () => ({}) },
  // ponytail: useModelCaps asal memuat capabilities dari API — diganti prop modelCaps (map value/id penuh ke caps) atau field caps pada objek model; ganti dengan respons API asal saat endpoint area ini terport.
  modelCaps: { type: Object, default: () => ({}) },
});

const emit = defineEmits(["close", "update:isOpen", "select", "deselect", "select-batch", "deselect-batch"]);

const instance = getCurrentInstance();
const searchQuery = ref("");

// ponytail: deteksi listener pemanggil agar semantik batch/toggle asal dipertahankan (batch bila ada handler batch, selain itu loop emit tunggal).
function hasListener(event) {
  const p = instance?.vnode?.props || {};
  const camel = "on" + event.split("-").map((s) => s.charAt(0).toUpperCase() + s.slice(1)).join("");
  return camel in p || `on${event}` in p;
}

function getCapsFor(model) {
  if (model && typeof model === "object" && model.caps) return model.caps;
  const key = typeof model === "string" ? model : model?.value;
  if (!key) return null;
  const map = props.modelCaps || {};
  if (map[key]) return map[key];
  const bare = key.includes("/") ? key.slice(key.indexOf("/") + 1) : key;
  if (map[bare]) return map[bare];
  void modelsVersion.value;
  const slash = key.indexOf("/");
  if (slash > 0) {
    const alias = key.slice(0, slash);
    const id = key.slice(slash + 1);
    const found = (PROVIDER_MODELS[alias] || []).find((m) => m.id === id);
    if (found?.caps) return found.caps;
    for (const list of Object.values(PROVIDER_MODELS)) {
      const anyMatch = list.find((m) => m.id === id && m.caps);
      if (anyMatch?.caps) return anyMatch.caps;
    }
  }
  return null;
}

const fetchedConnections = ref(null);
const fetchedCombos = ref([]);
const fetchedAliases = ref({});
const fetchedNodes = ref([]);
const fetchedCustomModels = ref([]);
const fetchedDisabledModels = ref({});
const fetchedLiveModels = ref({});
const liveLoadedKeys = ref({});

async function loadModalExtras() {
  if (!props.isOpen) return;
  if (!props.activeProviders || props.activeProviders.length === 0) {
    fetch("/api/providers", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (Array.isArray(data?.connections)) fetchedConnections.value = data.connections;
      })
      .catch(() => {});
  }
  if (props.combos === null && !props.kindFilter && !props.capFilter) {
    fetch("/api/combos", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (Array.isArray(data?.combos)) fetchedCombos.value = data.combos;
      })
      .catch(() => {});
  }
  if (Object.keys(props.modelAliases || {}).length === 0) {
    fetch("/api/models/alias", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data?.aliases && typeof data.aliases === "object" && !Array.isArray(data.aliases)) {
          fetchedAliases.value = data.aliases;
        }
      })
      .catch(() => {});
  }
  if ((props.providerNodes || []).length === 0) {
    fetch("/api/provider-nodes", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (Array.isArray(data?.nodes)) fetchedNodes.value = data.nodes;
      })
      .catch(() => {});
  }
  if ((props.customModels || []).length === 0) {
    fetch("/api/models/custom", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (Array.isArray(data?.models)) fetchedCustomModels.value = data.models;
      })
      .catch(() => {});
  }
  if (Object.keys(props.disabledModels || {}).length === 0) {
    fetch("/api/models/disabled", { credentials: "same-origin" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data?.disabled && typeof data.disabled === "object" && !Array.isArray(data.disabled)) {
          fetchedDisabledModels.value = data.disabled;
        }
      })
      .catch(() => {});
  }
  if (Object.keys(props.liveModels || {}).length === 0) {
    const active = effectiveConnections.value.filter((p) => p && p.isActive !== false);
    for (const providerId of LIVE_CATALOG_PROVIDERS) {
      const ids = active.filter((p) => p.provider === providerId).map((p) => p.id).filter(Boolean);
      const idsKey = ids.join("|");
      if (!idsKey || liveLoadedKeys.value[providerId] === idsKey) continue;
      liveLoadedKeys.value = { ...liveLoadedKeys.value, [providerId]: idsKey };
      Promise.all(
        ids.map(async (connectionId) => {
          try {
            const res = await fetch(`/api/providers/${encodeURIComponent(connectionId)}/models`, {
              cache: "no-store",
              credentials: "same-origin",
            });
            if (!res.ok) return [];
            const data = await res.json().catch(() => null);
            return Array.isArray(data?.models) ? data.models : [];
          } catch {
            return [];
          }
        }),
      ).then((lists) => {
        const seen = new Set();
        const merged = lists.flat().filter((m) => {
          if (!m?.id || seen.has(m.id)) return false;
          seen.add(m.id);
          return true;
        });
        if (merged.length > 0) {
          fetchedLiveModels.value = { ...fetchedLiveModels.value, [providerId]: merged };
        }
      });
    }
  }
}

watch(
  [() => props.isOpen, () => props.activeProviders],
  () => {
    if (props.isOpen) void loadModalExtras();
  },
  { immediate: true },
);

// ponytail: koneksi efektif memakai prop activeProviders bila ada, selain itu hasil fetch /api/providers saat modal dibuka.
const effectiveConnections = computed(() =>
  props.activeProviders && props.activeProviders.length > 0 ? props.activeProviders : (fetchedConnections.value || []),
);

// Filter effectiveConnections by active state and serviceKinds when kindFilter set (e.g. "webSearch", "webFetch")
const filteredActiveProviders = computed(() => {
  const activeOnly = effectiveConnections.value.filter((p) => p && p.isActive !== false);
  if (!props.kindFilter) return activeOnly;
  return activeOnly.filter((p) => {
    const info = AI_PROVIDERS[p.provider];
    const kinds = info?.serviceKinds || ["llm"];
    return kinds.includes(props.kindFilter);
  });
});

// Group models by provider with priority order (logika grouping identik asal, via buildModelGroups terport)
onMounted(() => {
  void loadProviderCatalog().catch(() => {});
  void loadProviderModels().catch(() => {});
});
const groupedModels = computed(() => {
  void catalogVersion.value;
  void modelsVersion.value;
  const effectiveAliases =
    props.modelAliases && Object.keys(props.modelAliases).length > 0
      ? props.modelAliases
      : fetchedAliases.value;
  const effectiveNodes =
    props.providerNodes && props.providerNodes.length > 0
      ? props.providerNodes
      : fetchedNodes.value;
  const effectiveCustom =
    props.customModels && props.customModels.length > 0
      ? props.customModels
      : fetchedCustomModels.value;
  const effectiveDisabled =
    props.disabledModels && Object.keys(props.disabledModels).length > 0
      ? props.disabledModels
      : fetchedDisabledModels.value;
  const effectiveLive =
    props.liveModels && Object.keys(props.liveModels).length > 0
      ? props.liveModels
      : fetchedLiveModels.value;
  return buildModelGroups({
    connections: filteredActiveProviders.value,
    allConnections: effectiveConnections.value,
    kindFilter: props.kindFilter,
    modelAliases: effectiveAliases,
    providerNodes: effectiveNodes,
    customModels: effectiveCustom,
    disabledModels: effectiveDisabled,
    liveModels: effectiveLive,
  });
});

// Parse search query into structured query (regex, positive tokens, negative tokens)
const parsedQuery = computed(() => parseSearchQuery(searchQuery.value));

// Filter combos by search query (and hide combos when kindFilter is set — combos are LLM-only by design)
const filteredCombos = computed(() => {
  if (props.kindFilter || props.capFilter) return [];
  const list = props.combos !== null ? props.combos : fetchedCombos.value;
  if (parsedQuery.value.isEmpty) return list || [];
  return (list || []).filter((c) => matchesSearch(c.name, parsedQuery.value));
});

// Sort models alphabetically, with added models floated to top
function sortModels(models) {
  const added = models.filter((m) => props.addedModelValues.includes(m.value)).sort((a, b) => a.name.localeCompare(b.name));
  const rest = models.filter((m) => !props.addedModelValues.includes(m.value)).sort((a, b) => a.name.localeCompare(b.name));
  return [...added, ...rest];
}

// Filter models by search query (supports substring, regex, and negation !token / -token)
const filteredGroups = computed(() => {
  const filtered = {};
  Object.entries(groupedModels.value).forEach(([providerId, group]) => {
    let models = group.models;
    // Filter by input-modality capability (vision/pdf/audioInput/videoInput).
    if (props.capFilter) {
      models = models.filter((m) => getCapsFor(m)?.[props.capFilter] === true);
      if (models.length === 0) return;
    }
    if (!parsedQuery.value.isEmpty) {
      const providerNameMatches = matchesSearch(group.name, parsedQuery.value);
      const aliasMatches = props.allowProviderWildcard && (
        (group.alias && matchesSearch(group.alias, parsedQuery.value)) ||
        (providerId && matchesSearch(providerId, parsedQuery.value)) ||
        matchesSearch(`${group.alias}/*`, parsedQuery.value)
      );

      models = models.filter((m) => {
        if (matchesSearch(m, parsedQuery.value)) return true;
        // If provider or alias matches, but model doesn't violate negative exclusion terms
        if (providerNameMatches || aliasMatches) {
          if (parsedQuery.value.negativeTerms.length > 0) {
            return matchesSearch(m, { ...parsedQuery.value, positiveTerms: [] });
          }
          return true;
        }
        return false;
      });

      if (models.length === 0) return;
    }
    filtered[providerId] = {
      ...group,
      models: sortModels(models),
    };
  });

  return filtered;
});

// Visible models available for batch actions (excluding placeholders)
const visibleModels = computed(() => {
  const list = [];
  Object.values(filteredGroups.value).forEach((group) => {
    group.models.forEach((m) => {
      if (!m.isPlaceholder) {
        list.push(m);
      }
    });
  });
  return list;
});

const visibleUnadded = computed(() => visibleModels.value.filter((m) => !props.addedModelValues.includes(m.value)));
const visibleAdded = computed(() => visibleModels.value.filter((m) => props.addedModelValues.includes(m.value)));

function handleSelectAllVisible() {
  if (visibleUnadded.value.length === 0) return;
  // ponytail: aksi batch asal meneruskan ke callback pemakai — di sini emit lokal saja, tanpa API dan tanpa sukses palsu.
  if (hasListener("select-batch")) {
    emit("select-batch", visibleUnadded.value);
  } else {
    visibleUnadded.value.forEach((model) => emit("select", model));
  }
}

function handleDeselectAllVisible() {
  if (visibleAdded.value.length === 0) return;
  // ponytail: aksi batch asal meneruskan ke callback pemakai — di sini emit lokal saja, tanpa API dan tanpa sukses palsu.
  if (hasListener("deselect-batch")) {
    emit("deselect-batch", visibleAdded.value);
  } else if (hasListener("deselect")) {
    visibleAdded.value.forEach((model) => emit("deselect", model));
  }
}

function handleClose() {
  searchQuery.value = "";
  emit("update:isOpen", false);
  emit("close");
}

function handleSelect(model) {
  const value = model?.value || model?.name || model;
  const isAdded = props.addedModelValues.includes(value);

  // ponytail: toggle memilih/membatalkan asal diteruskan ke callback pemakai — dipertahankan sebagai emit lokal select/deselect.
  if (isAdded && hasListener("deselect")) {
    emit("deselect", model);
  } else {
    emit("select", model);
  }

  if (props.closeOnSelect) {
    handleClose();
  }
}
</script>

<template>
  <Modal
    :is-open="isOpen"
    :title="title"
    :size="size"
    class-name="p-4!"
    @close="handleClose"
  >
    <!-- Info bar -->
    <div class="flex items-center gap-2 mb-3 px-2.5 py-2 bg-brand-500/8 border border-brand-500/20 rounded-lg text-xs text-text-muted">
      <span class="material-symbols-outlined text-primary shrink-0" style="font-size: 14px">info</span>
      <span>
        <template v-if="allowProviderWildcard">
          Click to add/remove a model, or click a provider name for wildcard (e.g. provider/*). Search supports exclusions (e.g. claude -haiku) and RegEx (/pattern/).
        </template>
        <template v-else>
          Click to add, click again to remove. Search supports exclusions (e.g. claude -haiku) and RegEx (/pattern/).
        </template>
      </span>
    </div>

    <!-- Search & batch actions -->
    <div class="mb-3 space-y-2">
      <div class="relative">
        <span class="material-symbols-outlined absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted text-[16px]">
          search
        </span>
        <input
          v-model="searchQuery"
          type="text"
          :placeholder="
            allowProviderWildcard
              ? 'Search models (e.g. claude -haiku, oc/*, /regex/)...'
              : 'Search models (e.g. claude -haiku, !embed, /regex/)...'
          "
          class="w-full pl-8 pr-20 py-1.5 bg-surface border border-border rounded text-xs focus:outline-none focus:ring-1 focus:ring-primary/50"
        />
        <div class="absolute right-2 top-1/2 -translate-y-1/2 flex items-center gap-1">
          <span
            v-if="parsedQuery.isRegex"
            class="text-[10px] px-1 py-0.2 rounded bg-brand-500/10 text-primary font-mono font-medium"
          >
            regex
          </span>
          <span
            v-else-if="parsedQuery.negativeTerms.length > 0"
            class="text-[10px] px-1 py-0.2 rounded bg-amber-500/10 text-amber-500 font-mono font-medium"
          >
            !exclude
          </span>
          <button
            v-if="searchQuery"
            type="button"
            title="Clear search"
            class="text-text-muted hover:text-text-main cursor-pointer p-0.5 rounded"
            @click="searchQuery = ''"
          >
            <span class="material-symbols-outlined text-[14px] leading-none">close</span>
          </button>
        </div>
      </div>

      <div v-if="!closeOnSelect && visibleModels.length > 0" class="flex items-center justify-between px-1 text-[11px] text-text-muted">
        <span class="flex items-center gap-1.5">
          <span>{{ visibleModels.length }} {{ translate("models") }}</span>
          <span v-if="addedModelValues.length > 0" class="text-primary font-medium">({{ addedModelValues.length }} {{ translate("selected") }})</span>
        </span>
        <div class="flex items-center gap-1.5">
          <button
            v-if="visibleUnadded.length > 0"
            type="button"
            title="Select all filtered models"
            class="px-2 py-0.5 rounded text-[11px] font-medium bg-brand-500/10 text-primary hover:bg-brand-500/20 transition-colors cursor-pointer"
            @click="handleSelectAllVisible"
          >
            {{ translate("Select All") }} ({{ visibleUnadded.length }})
          </button>
          <button
            v-if="visibleAdded.length > 0"
            type="button"
            title="Deselect all filtered models"
            class="px-2 py-0.5 rounded text-[11px] font-medium bg-border/40 text-text-muted hover:text-text-main hover:bg-border/60 transition-colors cursor-pointer"
            @click="handleDeselectAllVisible"
          >
            {{ translate("Deselect All") }} ({{ visibleAdded.length }})
          </button>
        </div>
      </div>
    </div>

    <!-- Models grouped by provider - compact -->
    <div class="max-h-[400px] overflow-y-auto space-y-3">
      <!-- Combos section - always first -->
      <div v-if="filteredCombos.length > 0">
        <div class="flex items-center gap-1.5 mb-1.5 sticky top-0 bg-surface py-0.5">
          <span class="material-symbols-outlined text-primary text-[14px]">layers</span>
          <span class="text-xs font-medium text-primary">Combos</span>
          <span class="text-[10px] text-text-muted">({{ filteredCombos.length }})</span>
        </div>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="combo in filteredCombos"
            :key="combo.id"
            type="button"
            :class="`
              px-2 py-1 rounded-xl text-xs font-medium transition-all border hover:cursor-pointer flex items-center gap-1
              ${selectedModel === combo.name
                ? 'bg-brand-500/10 text-primary border-brand-500/40'
                : addedModelValues.includes(combo.name)
                  ? 'bg-brand-500/10 border-brand-500/40 text-primary hover:bg-brand-500/15'
                  : 'bg-surface border-border text-text-main hover:border-brand-500/50 hover:bg-brand-500/5'
              }
            `"
            @click="handleSelect({ id: combo.name, name: combo.name, value: combo.name })"
          >
            <span v-if="addedModelValues.includes(combo.name)" class="material-symbols-outlined leading-none" style="font-size: 10px">check</span>
            {{ combo.name }}
          </button>
        </div>
      </div>

      <!-- Provider models -->
      <div v-for="(group, providerId) in filteredGroups" :key="providerId">
        <!-- Provider header -->
        <div class="flex items-center gap-1.5 mb-1.5 sticky top-0 bg-surface py-0.5 z-10">
          <ProviderIcon
            :src="`/providers/${providerId}.png`"
            :alt="group.name"
            :size="14"
            :fallback-text="(group.name || providerId).slice(0, 2).toUpperCase()"
            :fallback-color="group.color"
          />
          <button
            v-if="allowProviderWildcard"
            type="button"
            :title="addedModelValues.includes(`${group.alias || providerId}/*`) ? `${translate('Click to remove wildcard')} ${group.alias || providerId}/*` : `${translate('Click to allow all models from')} ${group.name} (${group.alias || providerId}/*)`"
            :class="`
              inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md text-xs font-medium transition-all cursor-pointer border
              ${addedModelValues.includes(`${group.alias || providerId}/*`)
                ? 'bg-brand-500/10 text-primary border-brand-500/40 shadow-2xs hover:bg-brand-500/90'
                : 'text-primary border-transparent hover:bg-brand-500/10 hover:border-brand-500/20'
              }
            `"
            @click="handleSelect({ value: `${group.alias || providerId}/*`, name: `${group.alias || providerId}/*` })"
          >
            <span v-if="addedModelValues.includes(`${group.alias || providerId}/*`)" class="material-symbols-outlined leading-none text-[12px]">check</span>
            <span>{{ group.name }}</span>
            <span :class="`text-[10px] font-mono px-1 py-0.2 rounded ${addedModelValues.includes(`${group.alias || providerId}/*`) ? 'bg-white/20 text-white' : 'text-text-muted bg-sidebar border border-border/50'}`">
              {{ group.alias || providerId }}/*
            </span>
          </button>
          <span v-else class="text-xs font-medium text-primary">
            {{ group.name }}
          </span>
          <span class="text-[10px] text-text-muted">
            ({{ group.models.length }})
          </span>
        </div>

        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="model in group.models"
            :key="model.value"
            type="button"
            :title="model.isPlaceholder ? 'Select to pre-fill, then edit model ID in the input' : undefined"
            :class="`
              px-2 py-1 rounded-xl text-xs font-medium transition-all border hover:cursor-pointer
              ${model.isPlaceholder
                ? 'border-dashed border-border text-text-muted hover:border-brand-500/50 hover:text-primary bg-surface italic'
                : selectedModel === model.value
                  ? 'bg-brand-500/10 text-primary border-brand-500/40'
                  : addedModelValues.includes(model.value)
                    ? 'bg-brand-500/10 border-brand-500/40 text-primary hover:bg-brand-500/15'
                    : 'bg-surface border-border text-text-main hover:border-brand-500/50 hover:bg-brand-500/5'
              }
            `"
            @click="handleSelect(model)"
          >
            <span class="flex items-center gap-1">
              <span v-if="addedModelValues.includes(model.value) && !model.isPlaceholder" class="material-symbols-outlined leading-none" style="font-size: 10px">check</span>
              <template v-if="model.isPlaceholder">
                <span class="material-symbols-outlined text-[11px]">edit</span>
                {{ model.name }}
              </template>
              <template v-else-if="model.isCustom">
                {{ model.name }}
                <span class="text-[9px] opacity-60 font-normal">custom</span>
                <CapacityBadges :caps="getCapsFor(model)" />
              </template>
              <template v-else>
                {{ model.name }}
                <CapacityBadges :caps="getCapsFor(model)" />
              </template>
            </span>
          </button>
        </div>
      </div>

      <div v-if="Object.keys(filteredGroups).length === 0 && filteredCombos.length === 0" class="text-center py-4 text-text-muted">
        <span class="material-symbols-outlined text-2xl mb-1 block">
          search_off
        </span>
        <p class="text-xs">No models found</p>
      </div>
    </div>
  </Modal>
</template>
