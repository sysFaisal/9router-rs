<!-- ponytail: port 1:1 dari 9router providers/[id]/CustomConfigCard.js. Load/save overrides asal memanggil API -> preview lokal kecil; Save dibuat disabled/no-op (tidak ada fetch, tidak ada sukses palsu). Header baris tetap bisa diedit lokal. -->
<script setup>
import { computed, ref } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Card from "@/shared/components/Card.vue";

const props = defineProps({ providerId: { type: String, required: true } });

const BLOCKED_HEADERS = ["host", "content-length", "content-type", "connection", "transfer-encoding", "authorization", "cookie"];
void BLOCKED_HEADERS;
void props;

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewBuiltinHeaders = { "x-client-name": "9router" };

const expanded = ref(false);
const rows = ref(Object.entries(previewBuiltinHeaders).map(([name, value]) => ({ name, value })));
const builtin = ref({ ...previewBuiltinHeaders });
const hasOverride = ref(false);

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
          <!-- ponytail: Save asal menyimpan overrides via API; static preview -> disabled no-op. -->
          <button type="button" disabled class="rounded-full bg-[#e56a4a] px-3 py-1.5 text-xs font-medium text-white hover:bg-[#c24a2f] disabled:opacity-50">
            Save
          </button>
        </div>
      </div>
    </div>
  </Card>
</template>
