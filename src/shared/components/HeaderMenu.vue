<!-- ponytail: port 1:1 dari 9router src/shared/components/HeaderMenu.js. ChangelogModal asal tidak dibuat di tugas ini: pemicu Change Log disabled/no-op berponytail (slot changelog poke tetap menerima komponen pemanggil bila sudah terport). Shutdown asal fetch /api/version/shutdown -> no-op lokal (ConfirmModal dipertahankan, tanpa jaringan). -->
<script setup>
import { onBeforeUnmount, ref, watch } from "vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  onLogout: { type: Function, default: undefined },
});

const emit = defineEmits(["logout"]);

const isOpen = ref(false);
const shutdownOpen = ref(false);
const isShuttingDown = ref(false);
const menuRef = ref(null);
const menuPanelRef = ref(null);
const triggerRef = ref(null);
let rafId = null;
let clickOutsideHandler = null;
let escapeHandler = null;

function close() {
  isOpen.value = false;
}

watch(isOpen, (open) => {
  if (clickOutsideHandler) document.removeEventListener("mousedown", clickOutsideHandler);
  if (escapeHandler) document.removeEventListener("keydown", escapeHandler);
  clickOutsideHandler = null;
  escapeHandler = null;
  if (rafId !== null) cancelAnimationFrame(rafId);
  rafId = null;
  if (!open) return;

  clickOutsideHandler = (e) => {
    if (menuRef.value && !menuRef.value.contains(e.target)) isOpen.value = false;
  };
  document.addEventListener("mousedown", clickOutsideHandler);
  rafId = requestAnimationFrame(() => {
    menuPanelRef.value?.querySelector('[role="menuitem"]')?.focus();
  });
  escapeHandler = (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    isOpen.value = false;
    triggerRef.value?.focus();
  };
  document.addEventListener("keydown", escapeHandler);
});

onBeforeUnmount(() => {
  if (clickOutsideHandler) document.removeEventListener("mousedown", clickOutsideHandler);
  if (escapeHandler) document.removeEventListener("keydown", escapeHandler);
  if (rafId !== null) cancelAnimationFrame(rafId);
});

function handleMenuKeyDown(event) {
  const items = Array.from(menuPanelRef.value?.querySelectorAll('[role="menuitem"]') || []);
  const index = items.indexOf(document.activeElement);
  if (!items.length) return;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    items[(index + 1) % items.length]?.focus();
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    items[(index - 1 + items.length) % items.length]?.focus();
  } else if (event.key === "Home") {
    event.preventDefault();
    items[0]?.focus();
  } else if (event.key === "End") {
    event.preventDefault();
    items[items.length - 1]?.focus();
  } else if (event.key === "Tab") {
    close();
  }
}

// ponytail: shutdown asal fetch POST /api/version/shutdown -> no-op lokal; ConfirmModal dipertahankan tanpa jaringan, tanpa toast sukses palsu.
function handleShutdown() {
  isShuttingDown.value = false;
  shutdownOpen.value = false;
}

function handleLogout() {
  close();
  if (props.onLogout) props.onLogout();
  emit("logout");
}

const menuItemClass = (danger) =>
  cn(
    "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors",
    danger ? "text-red-700 dark:text-red-400 hover:bg-red-500/10" : "text-text-main hover:bg-white/50 dark:hover:bg-white/8",
  );
</script>

<template>
  <div class="relative" ref="menuRef">
    <button
      ref="triggerRef"
      type="button"
      class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
      title="Menu"
      :aria-label="isOpen ? 'Close menu' : 'Open menu'"
      aria-haspopup="menu"
      :aria-expanded="isOpen"
      aria-controls="app-menu"
      @click="isOpen = !isOpen"
    >
      <span aria-hidden="true" class="material-symbols-outlined" style="font-size: 18px">grid_view</span>
    </button>

    <div
      v-if="isOpen"
      ref="menuPanelRef"
      id="app-menu"
      class="absolute right-0 top-full mt-2 w-60 lg-menu rounded-[16px] z-50 lg-materialize origin-top-right overflow-hidden p-1.5"
      role="menu"
      aria-label="App menu"
      @keydown="handleMenuKeyDown"
    >
      <!-- ponytail: ChangelogModal.js belum terport di tugas ini; pemanggil boleh menyisipkan lewat slot changelog. Tanpa slot, item ini disabled/no-op. -->
      <slot v-if="$slots.changelog" name="changelog" :close="close">
        <button
          type="button"
          role="menuitem"
          :class="menuItemClass(false)"
          @click="close"
        >
          <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">history</span>
          <span class="flex-1 text-left">Change Log</span>
        </button>
      </slot>
      <button
        v-else
        type="button"
        role="menuitem"
        disabled
        aria-disabled="true"
        title="Change Log — ChangelogModal belum terport"
        :class="cn(menuItemClass(false), 'opacity-50 cursor-not-allowed')"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">history</span>
        <span class="flex-1 text-left">Change Log</span>
      </button>

      <div role="separator" class="my-1 h-px bg-border-subtle" />

      <button
        type="button"
        role="menuitem"
        :class="menuItemClass(true)"
        @click="close(); shutdownOpen = true"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">power_settings_new</span>
        <span class="flex-1 text-left">Shutdown</span>
      </button>

      <button
        type="button"
        role="menuitem"
        :class="menuItemClass(true)"
        @click="handleLogout"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">logout</span>
        <span class="flex-1 text-left">Logout</span>
      </button>
    </div>
  </div>

  <ConfirmModal
    :is-open="shutdownOpen"
    title="Close Proxy"
    message="Are you sure you want to close the proxy server?"
    confirm-text="Close"
    cancel-text="Cancel"
    variant="danger"
    :loading="isShuttingDown"
    @update:is-open="shutdownOpen = $event"
    @close="shutdownOpen = false"
    @confirm="handleShutdown"
  />
</template>
