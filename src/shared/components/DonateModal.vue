<!-- ponytail: port 1:1 dari 9router src/shared/components/DonateModal.js. Asal memuat info donasi dari GITHUB_CONFIG.donateUrl — di slice statis tidak ada pemanggilan jaringan; isi hanya dari props (title/message/channels) bila pemakai menyediakannya. Tautan donasi/Open hanya dirender dari props channels; aksi donate tidak diklik/dijalankan oleh komponen ini. -->
<script setup>
import { computed, ref } from "vue";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  title: { type: String, default: undefined },
  message: { type: String, default: undefined },
  channels: { type: Array, default: () => [] },
});

const emit = defineEmits(["close", "update:isOpen"]);

const panelRef = ref(null);

const heading = computed(() => props.title || "Support 9Router");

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
    ponytail: shell modal lokal setara asal (portal + overlay + useDialogBehavior panelRef); Modal shared tidak dipakai asal di file ini.
  -->
  <div v-if="isOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
    <div class="absolute inset-0 lg-scrim" aria-hidden="true" @click="onClose" />
    <div
      ref="panelRef"
      role="dialog"
      aria-modal="true"
      aria-label="Support 9Router"
      tabindex="-1"
      class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]"
    >
      <div class="flex items-center justify-between p-3 border-b border-border">
        <h2 class="text-lg font-semibold text-text-main flex items-center gap-2">
          <span class="material-symbols-outlined text-pink-500">volunteer_activism</span>
          {{ heading }}
        </h2>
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
        <!-- ponytail: konten donasi hanya dari props bila pemakai menyediakannya; tidak ada pemuatan jaringan. -->
        <p v-if="message" class="text-text-muted text-sm mb-6 text-center">{{ message }}</p>
        <div v-if="channels.length" class="grid grid-cols-1 sm:grid-cols-3 gap-4">
          <div
            v-for="channel in channels"
            :key="channel.id"
            class="flex flex-col items-center p-4 rounded-[18px] lg-inset hover:border-pink-500/40 transition-colors"
          >
            <div
              class="w-12 h-12 rounded-full flex items-center justify-center mb-3"
              :style="{ backgroundColor: `${channel.color}20`, color: channel.color }"
            >
              <span class="material-symbols-outlined text-[26px]">{{ channel.icon }}</span>
            </div>
            <div class="font-semibold text-text-main mb-1">{{ channel.label }}</div>
            <div v-if="channel.description" class="text-xs text-text-muted mb-3 text-center">{{ channel.description }}</div>
            <img
              v-if="channel.qr"
              :src="channel.qr"
              :alt="`${channel.label} QR`"
              loading="lazy"
              decoding="async"
              class="w-full max-w-[180px] aspect-square object-contain rounded-lg bg-white p-1"
            />
            <!-- ponytail: tautan donasi asal membuka URL eksternal — dirender hanya dari props channels.url, tidak dijalankan otomatis. -->
            <a
              v-if="channel.url"
              :href="channel.url"
              target="_blank"
              rel="noopener noreferrer"
              class="mt-3 inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-sm font-medium text-white hover:opacity-90 transition-opacity"
              :style="{ backgroundColor: channel.color }"
            >
              Open
              <span class="material-symbols-outlined text-[16px]">open_in_new</span>
            </a>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
