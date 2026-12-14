<!-- ponytail: port 1:1 dari 9router providers/[id]/CustomConfigCard.js. Load/save overrides GET/PUT /api/providers/{id}/overrides (route terdaftar di proxy.rs.rs). Validasi client memakai kontrak asal lalu error server ditampilkan apa adanya. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Card from "@/shared/components/Card.vue";

const props = defineProps({ providerId: { type: String, required: true } });

const BLOCKED_HEADERS = ["host", "content-length", "content-type", "connection", "transfer-encoding", "authorization", "cookie"];
const MAX_HEADERS = 20;
const MAX_HEADER_VALUE_LENGTH = 8192;

const expanded = ref(false);
const rows = ref([{ name: "", value: "" }]);
const builtin = ref({});
const hasOverride = ref(false);
const loading = ref(false);
const saving = ref(false);
const loadError = ref("");
const saveError = ref("");
const saveNotice = ref("");

function rowsFromHeaders(headers) {
  const entries = Object.entries(headers || {})
    .filter(([, v]) => v !== "" && v !== null && v !== undefined)
    .map(([name, value]) => ({ name, value: String(value) }));
  return entries.length ? entries : [{ name: "", value: "" }];
}

async function loadOverrides() {
  loading.value = true;
  loadError.value = "";
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(props.providerId)}/overrides`, { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      loadError.value = data.error || `Failed to load overrides (${res.status})`;
      return;
    }
    builtin.value = data.builtinHeaders && typeof data.builtinHeaders === "object" ? data.builtinHeaders : {};
    const overrides = data.headers && typeof data.headers === "object" ? data.headers : {};
    hasOverride.value = Object.keys(overrides).length > 0;
    rows.value = rowsFromHeaders(Object.keys(overrides).length ? overrides : builtin.value);
  } catch {
    loadError.value = "Failed to load overrides";
  } finally {
    loading.value = false;
  }
}

onMounted(loadOverrides);

function validateAndBuildHeaders() {
  const entries = rows.value
    .map((r) => ({ name: r.name.trim(), value: r.value }))
    .filter((r) => r.name !== "" || r.value !== "");
  if (entries.length > MAX_HEADERS) return { error: `Too many headers (max ${MAX_HEADERS})` };
  const headers = {};
  for (const { name, value } of entries) {
    if (!name || !/^[A-Za-z0-9-]+$/.test(name)) return { error: `Invalid header name: ${name}` };
    if (typeof value !== "string" || value.includes("\r") || value.includes("\n")) return { error: `Invalid value for header ${name}` };
    if (value.length > MAX_HEADER_VALUE_LENGTH) return { error: `Header ${name} value too long (max ${MAX_HEADER_VALUE_LENGTH})` };
    if (BLOCKED_HEADERS.includes(name.toLowerCase())) return { error: `Header ${name} cannot be overridden` };
    headers[name] = value;
  }
  return { headers };
}

async function handleSave() {
  if (saving.value) return;
  saveError.value = "";
  saveNotice.value = "";
  const { headers, error } = validateAndBuildHeaders();
  if (error) {
    saveError.value = error;
    return;
  }
  saving.value = true;
  try {
    const res = await fetch(`/api/providers/${encodeURIComponent(props.providerId)}/overrides`, {
      method: "PUT",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ headers }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      saveError.value = data.error || `Failed to save overrides (${res.status})`;
      return;
    }
    const saved = data.headers && typeof data.headers === "object" ? data.headers : headers;
    hasOverride.value = Object.keys(saved).length > 0;
    rows.value = rowsFromHeaders(saved);
    saveNotice.value = "Saved.";
  } catch {
    saveError.value = "Failed to save overrides";
  } finally {
    saving.value = false;
  }
}

const overriddenNames = computed(() => new Set(rows.value.map((r) => r.name.trim()).filter(Boolean)));

function setRow(i, field, value) {
  rows.value = rows.value.map((r, idx) => (idx === i ? { ...r, [field]: value } : r));
}
function addRow() {
  rows.value = [...rows.value, { name: "", value: "" }];
}
function removeRow(i) {
  rows.value = rows.value.length > 1 ? rows.value.filter((_, idx) => idx !== i) : [{ name: "", value: "" }];
}
function resetToBuiltin() {
  rows.value = Object.entries(builtin.value).map(([name, value]) => ({ name, value }));
  if (!rows.value.length) rows.value = [{ name: "", value: "" }];
}
function isOverridden(row) {
  const name = row.name.trim();
  return name in builtin.value && row.value !== builtin.value[name];
}
void overriddenNames;
</script>

<template>
  <Card padding="xs">
    <button type="button" class="flex w-full items-center justify-between text-left" @click="expanded = !expanded">
      <div class="flex items-center gap-2">
        <span class="material-symbols-outlined text-primary text-[20px]">tune</span>
        <span class="text-sm font-semibold">Custom Headers</span>
        <Badge v-if="hasOverride" variant="success" size="sm">Active</Badge>
      </div>
      <span class="material-symbols-outlined text-text-muted">{{ expanded ? "expand_less" : "expand_more" }}</span>
    </button>

    <div v-if="expanded" class="mt-3 border-t border-border pt-3">
      <p v-if="loading" class="mb-2 text-xs text-text-muted">Loading custom headers…</p>
      <p v-if="loadError" class="mb-2 text-xs text-red-500 break-words">{{ loadError }}</p>
      <p v-if="saveError" class="mb-2 text-xs text-red-500 break-words">{{ saveError }}</p>
      <p v-if="saveNotice" class="mb-2 text-xs text-green-600 dark:text-green-400">{{ saveNotice }}</p>
      <div class="flex flex-col gap-2">
        <div v-for="(row, i) in rows" :key="i" class="flex items-center gap-2">
          <input
            :value="row.name"
            placeholder="Header-Name"
            spellcheck="false"
            class="w-44 rounded-md border border-border bg-background px-2 py-1.5 text-sm focus:border-brand-500 focus:outline-none"
            @input="setRow(i, 'name', $event.target.value)"
          />
          <input
            :value="row.value"
            placeholder="Value"
            spellcheck="false"
            :title="isOverridden(row) ? 'Overridden' : row.name.trim() in builtin ? 'Registry default' : ''"
            :class="`min-w-0 flex-1 rounded-md border bg-background px-2 py-1.5 text-sm focus:border-brand-500 focus:outline-none ${isOverridden(row) ? 'border-amber-400/60' : 'border-border'}`"
            @input="setRow(i, 'value', $event.target.value)"
          />
          <button type="button" title="Remove header" class="shrink-0 text-text-muted hover:text-red-500" @click="removeRow(i)">
            <span class="material-symbols-outlined text-[18px]">delete</span>
          </button>
        </div>
      </div>

      <div class="mt-3 flex items-center justify-between gap-2">
        <button type="button" class="flex items-center gap-1 text-xs text-primary hover:underline" @click="addRow">
          <span class="material-symbols-outlined text-[16px]">add</span>
          Add header
        </button>
        <div class="flex gap-2">
          <button
            type="button"
            class="rounded-md border border-border px-3 py-1.5 text-xs hover:bg-black/[0.03] dark:hover:bg-white/[0.03] disabled:opacity-50"
            @click="resetToBuiltin"
          >
            Reset
          </button>
          <button type="button" :disabled="saving || loading" class="rounded-full bg-[#e56a4a] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#c24a2f] disabled:opacity-50" @click="handleSave">
            {{ saving ? "Saving…" : "Save" }}
          </button>
        </div>
      </div>
    </div>
  </Card>
</template>
