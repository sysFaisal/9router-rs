<!-- ponytail: port 1:1 dari 9router src/shared/components/Modal.js (termasuk ConfirmModal asal sebagai ConfirmModal.vue). -->
<script setup>
import { ref } from "vue";
import { cn } from "@/shared/utils/cn.js";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  title: { type: String, default: undefined },
  size: { type: String, default: "md" },
  closeOnOverlay: { type: Boolean, default: true },
  showTrafficLights: { type: Boolean, default: true },
  className: { type: String, default: undefined },
});

const emit = defineEmits(["close", "update:isOpen"]);

const panelRef = ref(null);
const sizes = {
  sm: "max-w-sm",
  md: "max-w-md",
  lg: "max-w-lg",
  xl: "max-w-xl",
  full: "max-w-4xl",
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
  <div v-if="isOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
    <div class="absolute inset-0 lg-scrim fade-in" @click="closeOnOverlay && onClose()" />
    <div
      ref="panelRef"
      role="dialog"
      aria-modal="true"
      :aria-label="title || 'Dialog'"
      tabindex="-1"
      :class="cn('relative w-full lg-glass-strong', 'rounded-[28px]', 'lg-materialize', sizes[size], className)"
    >
      <div v-if="title || showTrafficLights" class="flex min-h-12 items-center justify-between gap-3 border-b border-border p-2 pl-4">
        <h2 v-if="title" class="min-w-0 truncate text-lg font-semibold text-text-main">{{ title }}</h2>
        <span v-else />
        <button
          type="button"
          aria-label="Close"
          class="flex size-8 shrink-0 items-center justify-center rounded-full text-text-muted transition-colors hover:bg-black/[0.04] hover:text-text-main dark:hover:bg-white/8"
          @click="onClose"
        >
          <span class="material-symbols-outlined text-[18px]">close</span>
        </button>
      </div>
      <div class="p-6 max-h-[calc(85vh-100px)] overflow-y-auto custom-scrollbar">
        <slot />
      </div>
      <div v-if="$slots.footer" class="flex items-center justify-end gap-3 p-5 px-6 border-t border-border">
        <slot name="footer" />
      </div>
    </div>
  </div>
</template>
