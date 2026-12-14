<!-- ponytail: port 1:1 dari 9router src/shared/components/NineRemoteButton.js. -->
<script setup>
import { ref } from "vue";
import NineRemotePromoModal from "@/shared/components/NineRemotePromoModal.vue";

const isOpen = ref(false);
</script>

<template>
  <button
    type="button"
    class="relative flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg transition-all text-text-muted hover:text-text-main hover:bg-black/5 dark:hover:bg-white/5"
    title="9Remote"
    @click="isOpen = true"
  >
    <span class="material-symbols-outlined text-[18px]">computer</span>
    <span class="text-xs font-medium">Remote</span>
  </button>

  <NineRemotePromoModal :is-open="isOpen" @close="isOpen = false" @update:is-open="isOpen = $event" />
</template>
