<!-- ponytail: port 1:1 dari 9router src/shared/components/CapacityBadges.js. CAPACITY_META lokal (vision/reasoning) karena constants/models target belum terport sebagai modul shared; pakai Tooltip shared. -->
<script setup>
import { computed } from "vue";
import Tooltip from "@/shared/components/Tooltip.vue";

const props = defineProps({
  caps: { type: Object, default: undefined },
  className: { type: String, default: "" },
  colorOverride: { type: String, default: undefined },
  size: { type: Number, default: 16 },
});

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const CAPACITY_META = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};

const active = computed(() => (props.caps ? Object.keys(CAPACITY_META).filter((k) => props.caps[k]) : []));
</script>

<template>
  <span v-if="active.length" :class="`inline-flex items-center gap-0.5 ${className}`">
    <Tooltip
      v-for="k in active"
      :key="k"
      :text="`${CAPACITY_META[k].label} — ${CAPACITY_META[k].desc}`"
    >
      <span
        :class="`material-symbols-outlined leading-none cursor-help ${colorOverride || CAPACITY_META[k].color}`"
        :style="{ fontSize: `${size}px` }"
      >
        {{ CAPACITY_META[k].icon }}
      </span>
    </Tooltip>
  </span>
</template>
