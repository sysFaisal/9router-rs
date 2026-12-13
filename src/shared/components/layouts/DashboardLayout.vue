<!-- ponytail: port 1:1 dari 9router src/shared/components/layouts/DashboardLayout.js. Preload UsageStats/use chart asal di-skip (komponen Fase 6, import dinamis akan gagal resolve) — tambah lagi saat area usage diport. -->
<script setup>
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { storeToRefs } from "pinia";
import { useNotificationStore } from "@/store/notificationStore.js";
import Sidebar from "../Sidebar.vue";
import Header from "../Header.vue";

function getToastStyle(type) {
  if (type === "success") {
    return { wrapper: "border-green-500/30 bg-green-500/10 text-green-700 dark:text-green-400", icon: "check_circle" };
  }
  if (type === "error") {
    return { wrapper: "border-red-500/30 bg-red-500/10 text-red-600 dark:text-red-400", icon: "error" };
  }
  if (type === "warning") {
    return { wrapper: "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-400", icon: "warning" };
  }
  return { wrapper: "border-blue-500/30 bg-blue-500/10 text-blue-600 dark:text-blue-400", icon: "info" };
}

const sidebarOpen = ref(false);
const route = useRoute();
const pathname = () => route.path;
const notificationStore = useNotificationStore();
const { notifications } = storeToRefs(notificationStore);

onMounted(() => {
  const onKey = (event) => {
    if (event.key === "Escape") sidebarOpen.value = false;
  };
  document.addEventListener("keydown", onKey);
  onBeforeUnmount(() => document.removeEventListener("keydown", onKey));
});

watch(sidebarOpen, (open) => {
  if (open) document.documentElement.classList.add("lg-sidebar-open");
  else document.documentElement.classList.remove("lg-sidebar-open");
});
onBeforeUnmount(() => document.documentElement.classList.remove("lg-sidebar-open"));
</script>

<template>
  <div class="flex h-dvh w-full overflow-hidden bg-bg lg-stage lg-app-shell">
    <div class="lg-ambient" aria-hidden="true">
      <span class="lg-blob lg-blob-1" />
      <span class="lg-blob lg-blob-2" />
      <span class="lg-blob lg-blob-3" />
    </div>
    <div class="lg-toast-region fixed z-[80] flex w-[min(92vw,380px)] flex-col gap-2">
      <div
        v-for="n in notifications"
        :key="n.id"
        :class="`lg-toast lg-materialize rounded-[18px] border px-3.5 py-2.5 ${getToastStyle(n.type).wrapper}`"
      >
        <div class="flex items-start gap-2">
          <span class="material-symbols-outlined text-[18px] leading-5">{{ getToastStyle(n.type).icon }}</span>
          <div class="min-w-0 flex-1">
            <p v-if="n.title" class="text-xs font-semibold mb-0.5">{{ n.title }}</p>
            <p class="text-xs whitespace-pre-wrap break-words">{{ n.message }}</p>
          </div>
          <button
            v-if="n.dismissible"
            type="button"
            class="text-current/70 hover:text-current"
            aria-label="Dismiss notification"
            @click="notificationStore.removeNotification(n.id)"
          >
            <span class="material-symbols-outlined text-[16px]">close</span>
          </button>
        </div>
      </div>
    </div>

    <div v-if="sidebarOpen" aria-hidden="true" class="fixed inset-0 z-40 lg-scrim lg:hidden" @click="sidebarOpen = false" />

    <div class="hidden lg:flex p-3 pr-0">
      <Sidebar />
    </div>

    <div
      :class="`lg-mobile-sidebar fixed inset-y-0 left-0 z-50 p-3 transform lg:hidden transition-transform duration-500 [transition-timing-function:var(--lg-ease-spring)] ${sidebarOpen ? 'translate-x-0' : '-translate-x-[110%]'}`"
    >
      <Sidebar :on-close="() => { sidebarOpen = false; }" />
    </div>

    <main class="flex flex-col flex-1 h-full min-w-0 relative transition-colors duration-300 isolate p-3">
      <Header :on-menu-click="() => { sidebarOpen = true; }" />
      <div :class="`lg-scroll-region flex-1 overflow-y-auto custom-scrollbar ${pathname() === '/dashboard/basic-chat' ? '' : 'px-2 pb-8 pt-4 lg:px-4 lg:pt-5'} ${pathname() === '/dashboard/basic-chat' ? 'flex flex-col overflow-hidden' : ''}`">
        <div :class="`${pathname() === '/dashboard/basic-chat' ? 'flex-1 w-full h-full flex flex-col' : 'max-w-7xl mx-auto'}`">
          <RouterView v-if="!$slots.default" />
          <slot v-else />
        </div>
      </div>
    </main>
  </div>
</template>
