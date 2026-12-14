<!-- ponytail: port 1:1 dari 9router providers/[id]/ModelRow.js. CapacityBadges shared belum terport Vue -> dirender lokal setara di file ini (badge ikon vision/reasoning). -->
<script setup>
import { computed } from "vue";

const props = defineProps({
  model: { type: Object, required: true },
  fullModel: { type: String, required: true },
  alias: { type: String, default: undefined },
  copied: { type: String, default: undefined },
  onCopy: { type: Function, required: true },
  testStatus: { type: String, default: undefined },
  isCustom: { type: Boolean, default: false },
  isFree: { type: Boolean, default: false },
  onDeleteAlias: { type: Function, default: undefined },
  onTest: { type: Function, default: undefined },
  isTesting: { type: Boolean, default: false },
  onDisable: { type: Function, default: undefined },
  caps: { type: Object, default: undefined },
  thinkingSuffix: { type: String, default: undefined },
});

const CAPACITY_META_LOCAL = {
  vision: { icon: "visibility", label: "Vision", desc: "Supports image input", color: "text-blue-500" },
  reasoning: { icon: "neurology", label: "Reasoning", desc: "Supports reasoning / thinking", color: "text-amber-500" },
};

const displayModel = computed(() => (props.thinkingSuffix ? `${props.fullModel}(${props.thinkingSuffix})` : props.fullModel));
const borderColor = computed(() =>
  props.testStatus === "ok" ? "border-green-500/40" : props.testStatus === "error" ? "border-red-500/40" : "border-border",
);
const iconColor = computed(() =>
  props.testStatus === "ok" ? "#22c55e" : props.testStatus === "error" ? "#ef4444" : undefined,
);
const isCopied = computed(() => props.copied === `model-${props.model.id}`);
const activeCaps = computed(() =>
  Object.entries(CAPACITY_META_LOCAL).filter(([key]) => props.caps?.[key]),
);
</script>

<template>
  <div :class="`group w-full sm:w-auto min-w-0 max-w-full rounded-lg border px-3 py-2 ${borderColor} hover:bg-sidebar/50`">
    <div class="flex min-w-0 items-start gap-2 sm:items-center">
      <span
        class="material-symbols-outlined shrink-0 text-base mt-0.5 sm:mt-0"
        :style="iconColor ? { color: iconColor } : undefined"
      >{{ testStatus === "ok" ? "check_circle" : testStatus === "error" ? "cancel" : "smart_toy" }}</span>
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <code class="w-fit max-w-full break-all rounded bg-sidebar px-1.5 py-0.5 font-mono text-xs text-text-muted sm:max-w-[360px] sm:truncate">{{ displayModel }}</code>
        <span class="flex min-w-0 items-center text-[9px] gap-1 pl-1">
          <span v-if="model.name" class="break-all sm:truncate text-[9px] italic text-text-muted/70">{{ model.name }}</span>
          <span v-for="[capKey, meta] in activeCaps" :key="capKey" class="inline-flex items-center">
            <span
              :class="['material-symbols-outlined leading-none cursor-help text-text-muted/70', meta.color]"
              style="font-size: 12px"
              :title="`${meta.label} — ${meta.desc}`"
              :aria-label="`${meta.label} — ${meta.desc}`"
            >{{ meta.icon }}</span>
          </span>
        </span>
      </div>
      <div class="flex shrink-0 items-center gap-0.5 sm:gap-1">
        <div v-if="onTest" class="relative shrink-0 group/btn">
          <button
            type="button"
            :aria-label="`Test ${displayModel}`"
            :disabled="isTesting"
            :class="`rounded p-0.5 text-text-muted transition-opacity hover:bg-sidebar hover:text-primary ${isTesting ? 'opacity-100' : 'opacity-100 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100'}`"
            @click="onTest"
          >
            <span
              class="material-symbols-outlined text-base"
              :style="isTesting ? { animation: 'spin 1s linear infinite' } : undefined"
            >{{ isTesting ? "progress_activity" : "science" }}</span>
          </button>
          <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
            {{ isTesting ? "Testing..." : "Test" }}
          </span>
        </div>
        <div class="relative shrink-0 group/btn">
          <button
            type="button"
            :aria-label="`Copy ${displayModel}`"
            class="rounded p-0.5 text-text-muted hover:bg-sidebar hover:text-primary"
            @click="onCopy(displayModel, `model-${model.id}`)"
          >
            <span class="material-symbols-outlined text-base">{{ isCopied ? "check" : "content_copy" }}</span>
          </button>
          <span class="pointer-events-none absolute mt-1 top-5 left-1/2 -translate-x-1/2 text-[10px] text-text-muted whitespace-nowrap opacity-0 group-hover/btn:opacity-100 transition-opacity">
            {{ isCopied ? "Copied!" : "Copy" }}
          </span>
        </div>
        <button
          v-if="isCustom"
          type="button"
          :aria-label="`Remove ${displayModel}`"
          class="rounded p-0.5 text-text-muted opacity-100 transition-opacity hover:bg-red-500/10 hover:text-red-500 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
          title="Remove custom model"
          @click="onDeleteAlias"
        >
          <span class="material-symbols-outlined text-base">close</span>
        </button>
        <button
          v-else-if="onDisable"
          type="button"
          :aria-label="`Disable ${displayModel}`"
          class="rounded p-0.5 text-text-muted opacity-100 transition-opacity hover:bg-red-500/10 hover:text-red-500 sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100"
          title="Disable this model"
          @click="onDisable"
        >
          <span class="material-symbols-outlined text-base">close</span>
        </button>
      </div>
    </div>
  </div>
</template>
