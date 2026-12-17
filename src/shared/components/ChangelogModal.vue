<!-- ponytail: upstream ChangelogModal.js memuat markdown dari GITHUB_CONFIG.changelogUrl lalu marked.parse() tanpa sanitasi. Di port ini pemuatan+konversi dilakukan pemanggil (HeaderMenu) dan hasilnya diteruskan via prop `html`; modal hanya merender `html` (v-html seperti upstream dangerouslySetInnerHTML) plus prop loading/error opsional bila pemanggil menyediakannya. Tidak ada sanitizer di upstream maupun di sini (marked mentah) — lihat laporan handler. -->
<script setup>
import { computed, ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  html: { type: String, default: "" },
  loading: { type: Boolean, default: false },
  error: { type: String, default: "" },
});

const emit = defineEmits(["close", "update:isOpen"]);

const panelRef = ref(null);

const content = computed(() => props.html || "");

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
  <!--
    ponytail: shell modal lokal setara asal (portal + overlay); komponen asal memakai Modal.js langsung dengan useDialogBehavior panelRef.
    Struktur dipertahankan agar ukuran max-w-3xl/max-h-[85vh] tetap sama dengan asal; tidak ada portal Vue khusus di repo ini.
  -->
  <div v-if="isOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
    <div class="absolute inset-0 lg-scrim" aria-hidden="true" @click="onClose" />
    <div
      ref="panelRef"
      role="dialog"
      aria-modal="true"
      aria-label="Change Log"
      tabindex="-1"
      class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]"
    >
      <div class="flex items-center justify-between p-3 border-b border-border">
        <h2 class="text-lg font-semibold text-text-main">Change Log</h2>
        <button
          type="button"
          aria-label="Close"
          class="inline-flex size-9 items-center justify-center rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
          @click="onClose"
        >
          <span class="material-symbols-outlined text-[20px]">close</span>
        </button>
      </div>
      <div class="p-6 overflow-y-auto flex-1">
        <div v-if="loading" class="flex items-center justify-center py-10 text-text-muted">
          <span class="material-symbols-outlined animate-spin mr-2">progress_activity</span>
          Loading...
        </div>
        <div v-else-if="error" class="text-red-500 py-4">Failed to load changelog: {{ error }}</div>
        <div v-else-if="content" class="changelog-body text-text-main" v-html="content" />
      </div>
    </div>
  </div>
</template>
