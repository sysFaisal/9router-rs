<!-- ponytail: port 1:1 dari bundle 9router 0.5.123 (chunk 5497, DashboardLayout): shell full-bleed bg-bg tanpa lg-stage/glass, sidebar edge-to-edge, landing-grid di main. Preload charts saat idle tetap di-skip (router lazy Vue). lg-scroll-region dipertahankan hanya untuk kunci scroll sidebar mobile. -->
<script setup>
import { onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { storeToRefs } from "pinia";
import { useNotificationStore } from "@/store/notificationStore.js";
import Sidebar from "../Sidebar.vue";
import Header from "../Header.vue";

function getToastStyle(type) {
  if (type === "success") {
    return { wrapper: "border-green-500/30 bg-green-500/10 text-green-600 dark:text-green-400", icon: "check_circle" };
  }
  if (type === "error") {
    return { wrapper: "border-red-500/30 bg-red-500/10 text-red-600 dark:text-red-400", icon: "error" };
  }
  if (type === "warning") {
    return { wrapper: "border-amber-500/30 bg-amber-500/10 text-amber-600 dark:text-amber-400", icon: "warning" };
  }
  return { wrapper: "border-blue-500/30 bg-blue-500/10 text-blue-600 dark:text-blue-400", icon: "info" };
}

const sidebarOpen = ref(false);
provide("openDashboardSidebar", () => {
  sidebarOpen.value = true;
});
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
  <div class="flex h-screen w-full overflow-hidden bg-bg">
    <div class="fixed top-4 right-4 z-[80] flex w-[min(92vw,380px)] flex-col gap-2">
      <div
        v-for="n in notifications"
        :key="n.id"
        :class="`rounded-lg border px-3 py-2 shadow-lg backdrop-blur-sm ${getToastStyle(n.type).wrapper}`"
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

    <div v-if="sidebarOpen" aria-hidden="true" class="fixed inset-0 z-40 bg-black/20 lg:hidden" @click="sidebarOpen = false" />

    <div class="hidden lg:flex h-full min-h-0">
      <Sidebar />
    </div>

    <div
      :class="`fixed inset-y-0 left-0 z-50 h-full max-w-[85vw] transform lg:hidden transition-transform duration-300 ease-in-out ${sidebarOpen ? 'translate-x-0' : '-translate-x-full'}`"
    >
      <Sidebar :on-close="() => { sidebarOpen = false; }" />
    </div>

    <main class="flex flex-col flex-1 h-full min-w-0 relative transition-colors duration-300 isolate">
      <div class="landing-grid absolute inset-0 pointer-events-none -z-10" aria-hidden="true" />
      <Header :on-menu-click="() => { sidebarOpen = true; }" />
      <div :class="`lg-scroll-region flex-1 min-h-0 custom-scrollbar ${pathname() === '/dashboard/basic-chat' ? 'flex flex-col overflow-hidden' : 'overflow-y-auto p-6 lg:p-10'}`">
        <div :class="`${pathname() === '/dashboard/basic-chat' ? 'flex-1 min-h-0 w-full h-full flex flex-col' : 'max-w-7xl mx-auto'}`">
          <RouterView v-if="!$slots.default" />
          <slot v-else />
        </div>
      </div>
    </main>
  </div>
</template>
