<!-- ponytail: port 1:1 dari 9router src/shared/components/Drawer.js -->
<script setup>
import { ref } from "vue";
import { cn } from "@/shared/utils/cn.js";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  title: { type: String, default: undefined },
  width: { type: String, default: "md" },
  className: { type: String, default: undefined },
});

const emit = defineEmits(["close", "update:isOpen"]);

const panelRef = ref(null);
const widths = {
  sm: "w-[400px]",
  md: "w-[500px]",
  lg: "w-[600px]",
  xl: "w-[800px]",
  full: "w-full",
};

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

useDialogBehavior({
  isOpen: () => props.isOpen,
  onClose,
  panelRef,
});
</script>

<template>
  <div v-if="isOpen" class="fixed inset-0 z-50">
    <div class="absolute inset-0 lg-scrim fade-in cursor-pointer" aria-hidden="true" @click="onClose" />
    <div
      ref="panelRef"
      role="dialog"
      aria-modal="true"
      :aria-label="title || 'Panel'"
      tabindex="-1"
      :class="cn(
        'absolute right-0 top-0 h-full lg-glass-strong flex flex-col',
        'max-w-full slide-in-right',
        'border-l border-border',
        'rounded-l-[28px] overflow-hidden',
        widths[width] || widths.md,
        className,
      )"
    >
      <div class="flex items-center justify-between p-6 border-b border-border flex-shrink-0">
        <div class="flex items-center gap-3">
          <h2 v-if="title" class="text-lg font-semibold text-text-main">{{ title }}</h2>
        </div>
        <button
          type="button"
          aria-label="Close panel"
          class="inline-flex size-9 items-center justify-center rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
          @click="onClose"
        >
          <span class="material-symbols-outlined text-[20px]">close</span>
        </button>
      </div>
      <div class="flex-1 overflow-y-auto p-6 custom-scrollbar">
        <slot />
      </div>
    </div>
  </div>
</template>
