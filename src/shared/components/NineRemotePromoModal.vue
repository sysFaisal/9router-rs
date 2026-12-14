<!-- ponytail: port 1:1 dari 9router src/shared/components/NineRemotePromoModal.js memakai Modal shared terport (Teleport di dalam Modal). CTA Get 9Remote asal membuka https://9remote.cc -> disabled no-op berponytail (tanpa navigasi browser). -->
<script setup>
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
});

const emit = defineEmits(["close", "update:isOpen"]);

const FEATURES = [
  { icon: "terminal", label: "Terminal", desc: "Full shell access" },
  { icon: "cast", label: "Desktop", desc: "Screen sharing" },
  { icon: "folder_open", label: "Files", desc: "Browse & edit files" },
];

const BULLETS = [
  { icon: "qr_code_scanner", text: "Scan QR to connect instantly" },
  { icon: "wifi_off", text: "No port forwarding needed" },
  { icon: "devices", text: "Works on any device" },
];

// ponytail: URL promo asal https://9remote.cc dipertahankan sebagai teks; CTA disabled/no-op di template (tanpa navigasi).

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: CTA asal membuka https://9remote.cc -> no-op lokal; tombol disabled di template, handler ini bukan navigasi browser.
function handleGet9Remote() {
  // no-op: static display only.
}
</script>

<template>
  <Modal :is-open="isOpen" size="sm" class-name="max-w-sm overflow-hidden flex flex-col" @close="onClose">
    <template #header>
      <div class="flex w-full items-center justify-between px-5 py-3 border-b border-border-subtle">
        <div class="flex items-center gap-3">
          <div class="w-7 h-7 rounded-[8px] flex items-center justify-center bg-[#e56a4a]">
            <span class="material-symbols-outlined text-white text-base">terminal</span>
          </div>
          <span class="text-xs font-bold uppercase tracking-wider text-primary font-mono">9Remote</span>
        </div>
      </div>
    </template>

    <div class="px-7 py-7 pb-9 flex flex-col gap-6">
      <div class="flex flex-col items-center gap-2 text-center mt-2">
        <div class="w-14 h-14 rounded-[14px] flex items-center justify-center mb-1 bg-[#e56a4a] shadow-[var(--shadow-warm)]">
          <span class="material-symbols-outlined text-white text-[30px]">terminal</span>
        </div>
        <h1 class="text-lg font-bold text-text-main tracking-tight">9Remote</h1>
        <p class="text-xs text-text-muted leading-5 max-w-[220px]">Access your terminal, desktop &amp; files from anywhere</p>
      </div>

      <div class="flex gap-2 w-full">
        <div
          v-for="feature in FEATURES"
          :key="feature.label"
          class="flex-1 flex flex-col items-center gap-1.5 py-4 px-1 rounded-[10px] border border-border-subtle bg-surface-2"
        >
          <span class="material-symbols-outlined text-primary text-[22px]">{{ feature.icon }}</span>
          <p class="text-xs font-semibold text-text-main">{{ feature.label }}</p>
          <p class="text-[10px] text-text-muted text-center leading-4">{{ feature.desc }}</p>
        </div>
      </div>

      <div class="flex flex-col gap-3 w-full">
        <div v-for="bullet in BULLETS" :key="bullet.icon" class="flex items-center gap-2.5">
          <span class="material-symbols-outlined flex-shrink-0 text-primary text-[16px]">{{ bullet.icon }}</span>
          <span class="text-xs text-text-muted">{{ bullet.text }}</span>
        </div>
      </div>

      <!-- ponytail: CTA asal membuka https://9remote.cc -> disabled/no-op (handler lokal handleGet9Remote). -->
      <button
        type="button"
        disabled
        aria-disabled="true"
        title="https://9remote.cc"
        class="w-full py-3 flex items-center justify-center gap-2 text-sm font-semibold text-white rounded-[10px] bg-[#e56a4a] hover:bg-[#c24a2f] active:scale-[0.98] transition-all disabled:opacity-50 disabled:cursor-not-allowed"
        @click="handleGet9Remote"
      >
        <span class="material-symbols-outlined text-base">open_in_new</span>
        Get 9Remote
      </button>
    </div>
  </Modal>
</template>
