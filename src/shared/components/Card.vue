<!-- ponytail: port 1:1 dari 9router src/shared/components/Card.js. Card.Section/Row/ListItem asal dipakai Fase 6 — di sini sebagai slot opsional + komponen kecil di dalam file yang sama via named export tidak didukung Vue; caller Fase 6 pakai slot section/row/list-item atau buat file sendiri. -->
<script setup>
import { computed } from "vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  title: { type: String, default: undefined },
  subtitle: { type: String, default: undefined },
  icon: { type: String, default: undefined },
  padding: { type: String, default: "md" },
  hover: { type: Boolean, default: false },
  elev: { type: Boolean, default: false },
  className: { type: String, default: undefined },
});

const paddings = { none: "", xs: "p-3", sm: "p-4", md: "p-6", lg: "p-8" };

const classes = computed(() =>
  cn(
    "lg-surface rounded-[18px]",
    props.elev && "lg-elevated",
    props.hover && "lg-interactive cursor-pointer",
    paddings[props.padding],
    props.className,
  ),
);
</script>

<template>
  <div :class="classes" v-bind="$attrs">
    <div v-if="title || $slots.action" class="flex items-center justify-between mb-4">
      <div class="flex items-center gap-3">
        <div v-if="icon" class="inline-flex size-9 items-center justify-center rounded-full lg-inset text-text-muted shrink-0">
          <span class="material-symbols-outlined text-[20px]">{{ icon }}</span>
        </div>
        <div>
          <h3 v-if="title" class="text-text-main font-semibold">{{ title }}</h3>
          <p v-if="subtitle" class="text-sm text-text-muted">{{ subtitle }}</p>
        </div>
      </div>
      <slot name="action" />
    </div>
    <slot />
  </div>
</template>

<script>
// ponytail: subkomponen Card.Section/Row/ListItem (asal Card.js) — komponen terpisah di file sama tidak bisa diekspor Vue SFC; bentuknya dipertahankan sebagai preset class di bawah untuk Fase 6.
export const cardSectionClass = "p-4 rounded-[14px] lg-inset";
export const cardRowClass = "p-3 -mx-3 px-3 transition-colors border-b border-border-subtle last:border-b-0 hover:bg-white/35 dark:hover:bg-white/5 rounded-[10px]";
export const cardListItemClass = "group flex items-center justify-between p-3 -mx-3 px-3 border-b border-border-subtle last:border-b-0 hover:bg-white/35 dark:hover:bg-white/5 transition-colors rounded-[10px]";
</script>
