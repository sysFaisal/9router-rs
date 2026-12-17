<!-- ponytail: port 1:1 dari bundle 9router 0.5.123 (.next-cli-build chunk 5497, komponen Sidebar). Kelas lg-* glass lama diganti kelas asal: bg-vibrancy backdrop-blur-xl, item rounded-lg bg-primary/10. Fetch settings nyata mengikuti asal; fetch version/update dihapus atas permintaan user (nama diganti 9road). -->
<script setup>
import { ref, onMounted } from "vue";
import { useRoute, useRouter } from "vue-router";
import { cn } from "@/shared/utils/cn.js";
import Button from "./Button.vue";

const APP_CONFIG = { name: "9road", version: "0.5.123" };

const MEDIA_PROVIDER_KINDS = [
  { id: "embedding", label: "Embedding", icon: "data_array" },
  { id: "image", label: "Text to Image", icon: "brush" },
  { id: "imageToText", label: "Image to Text", icon: "image_search" },
  { id: "tts", label: "Text To Speech", icon: "record_voice_over" },
  { id: "stt", label: "Speech To Text", icon: "mic" },
  { id: "webSearch", label: "Web Search", icon: "travel_explore" },
  { id: "webFetch", label: "Web Fetch", icon: "language" },
  { id: "video", label: "Video", icon: "movie" },
  { id: "music", label: "Music", icon: "music_note" },
  { id: "systemone", label: "System One", icon: "psychology" },
];

const VISIBLE_MEDIA_KINDS = ["embedding", "image", "video", "tts", "stt", "systemone"];
const COMBINED_WEB_ITEM = { id: "web", label: "Web Fetch & Search", icon: "travel_explore", href: "/dashboard/media-providers/web" };

const navItems = [
  { href: "/dashboard/endpoint", label: "Endpoint & Key", icon: "api" },
  { href: "/dashboard/basic-chat", label: "Basic Chat", icon: "chat" },
  { href: "/dashboard/providers", label: "Providers", icon: "dns" },
  { href: "/dashboard/combos", label: "Combo & Vision Adapter", icon: "layers" },
  { href: "/dashboard/usage", label: "Usage", icon: "bar_chart" },
  { href: "/dashboard/quota", label: "Quota Tracker", icon: "data_usage" },
  { href: "/dashboard/token-saver", label: "Token Saver", icon: "savings" },
  { href: "/dashboard/cli-tools", label: "CLI Tools", icon: "terminal" },
];

const debugItems = [
  { href: "/dashboard/console-log", label: "Console Log", icon: "terminal" },
  { href: "/dashboard/translator", label: "Translator", icon: "translate" },
];

const systemItems = [
  { href: "/dashboard/proxy-pools", label: "Proxy Pools", icon: "lan" },
  { href: "/dashboard/skills", label: "Skills", icon: "extension" },
];

const props = defineProps({
  onClose: { type: Function, default: undefined },
});
const emit = defineEmits(["close"]);

function onNavClick() {
  if (props.onClose) props.onClose();
  emit("close");
}

const route = useRoute();
const router = useRouter();
// ponytail: klik pertama per halaman membayar unduhan chunk lazy-nya (terasa
// delay), sama seperti asal Next.js yang mem-prefetch Link sidebar. Hover
// memicu resolve route lebih dulu sehingga chunk mulai termuat sebelum
// klik; idle me-resolve chunk sidebar biasa sesudah mount. Chunk Usage
// (ECharts ~205KB gzip) sengaja TIDAK di-idle-prefetch — hanya hover.
const prefetched = new Set();
function prefetchRoute(to) {
  if (!to || prefetched.has(to)) return;
  prefetched.add(to);
  // router.resolve() sinkron di vue-router (bukan Promise) — matched langsung.
  let resolved;
  try { resolved = router.resolve(to); } catch { return; }
  for (const record of resolved.matched || []) {
    if (typeof record.component === "function") {
      Promise.resolve(record.component()).catch(() => {});
    }
  }
}
const IDLE_PREFETCH_HREFS = [
  "/dashboard",
  "/dashboard/endpoint",
  "/dashboard/providers",
  "/dashboard/combos",
  "/dashboard/quota",
  "/dashboard/token-saver",
  "/dashboard/cli-tools",
  "/dashboard/media-providers/web",
  "/dashboard/media-providers/embedding",
  "/dashboard/media-providers/image",
  "/dashboard/media-providers/video",
  "/dashboard/media-providers/tts",
  "/dashboard/media-providers/stt",
  "/dashboard/media-providers/systemone",
  "/dashboard/proxy-pools",
  "/dashboard/skills",
  "/dashboard/console-log",
  "/dashboard/profile",
];
const mediaOpen = ref(false);
const isDisconnected = ref(false);
const enableTranslator = ref(false);

function isActive(href) {
  const pathname = route.path;
  if (href === "/dashboard/endpoint") {
    return pathname === "/dashboard" || pathname.startsWith("/dashboard/endpoint");
  }
  return pathname.startsWith(href);
}

onMounted(() => {
  fetch("/api/settings")
    .then((res) => res.json())
    .then((data) => { if (data?.enableTranslator) enableTranslator.value = true; })
    .catch(() => {});
  const idle = window.requestIdleCallback || ((cb) => setTimeout(cb, 1500));
  idle(() => { for (const href of IDLE_PREFETCH_HREFS) prefetchRoute(href); }, { timeout: 4000 });
});

const itemClass = (href) =>
  cn(
    "flex items-center gap-3 px-3 py-1 rounded-lg transition-all group",
    isActive(href) ? "bg-primary/10 text-primary" : "text-text-muted hover:bg-surface-2 hover:text-text-main"
  );
const iconClass = (href) =>
  cn(
    "material-symbols-outlined text-[18px] shrink-0",
    isActive(href) ? "fill-1" : "group-hover:text-primary transition-colors"
  );

const visibleDebugItems = () =>
  debugItems.filter((item) => item.href !== "/dashboard/translator" || enableTranslator.value);
const visibleMediaKinds = MEDIA_PROVIDER_KINDS.filter((k) => VISIBLE_MEDIA_KINDS.includes(k.id));
</script>

<template>
  <div class="h-full min-h-0">
    <aside aria-label="Sidebar" class="flex h-full min-h-0 w-72 max-w-[85vw] flex-col overflow-x-hidden border-r border-border-subtle bg-vibrancy backdrop-blur-xl transition-colors duration-300">
      <div class="flex items-center gap-2 px-6 pt-5 pb-2">
        <div class="w-3 h-3 rounded-full bg-[#FF5F56]" />
        <div class="w-3 h-3 rounded-full bg-[#FFBD2E]" />
        <div class="w-3 h-3 rounded-full bg-[#27C93F]" />
      </div>

      <div class="px-6 py-4 flex flex-col gap-2">
        <RouterLink to="/dashboard" class="flex items-center gap-3" @mouseenter="prefetchRoute('/dashboard')" @focus="prefetchRoute('/dashboard')">
          <div class="flex items-center justify-center size-9 rounded-[10px] bg-gradient-to-br from-brand-500 to-brand-700 shadow-[var(--shadow-warm)]">
            <span class="material-symbols-outlined text-white text-[20px]">hub</span>
          </div>
          <div class="flex flex-col">
            <h1 class="text-lg font-semibold tracking-tight text-text-main">{{ APP_CONFIG.name }}</h1>
            <span class="text-xs text-text-muted">v{{ APP_CONFIG.version }}</span>
          </div>
        </RouterLink>
      </div>

      <nav aria-label="Main navigation" class="flex-1 min-h-0 px-4 py-2 space-y-0.5 overflow-y-auto overflow-x-hidden custom-scrollbar">
        <RouterLink
          v-for="item in navItems"
          :key="item.href"
          :to="item.href"
          @mouseenter="prefetchRoute(item.href)"
          @focus="prefetchRoute(item.href)"
          :aria-current="isActive(item.href) ? 'page' : undefined"
          :class="itemClass(item.href)"
          @click="onNavClick"
        >
          <span :class="iconClass(item.href)">{{ item.icon }}</span>
          <span class="text-[13px] font-medium min-w-0 flex-1 truncate">{{ item.label }}</span>
        </RouterLink>

        <div class="pt-3 mt-2 space-y-0.5">
          <p class="px-4 text-xs font-semibold text-text-muted/60 uppercase tracking-wider mb-2">System</p>

          <button
            type="button"
            :aria-expanded="mediaOpen"
            aria-controls="media-providers-subnav"
            :class="cn('w-full flex items-center gap-3 px-3 py-1 rounded-lg transition-all group', route.path.startsWith('/dashboard/media-providers') ? 'bg-primary/10 text-primary' : 'text-text-muted hover:bg-surface-2 hover:text-text-main')"
            @click="mediaOpen = !mediaOpen"
          >
            <span class="material-symbols-outlined text-[18px] shrink-0">perm_media</span>
            <span class="text-[13px] font-medium flex-1 min-w-0 truncate text-left">Media Providers</span>
            <span class="material-symbols-outlined text-[14px] shrink-0 transition-transform" :style="{ transform: mediaOpen ? 'rotate(180deg)' : 'rotate(0deg)' }">expand_more</span>
          </button>
          <div v-if="mediaOpen" id="media-providers-subnav" class="pl-4">
            <RouterLink
              v-for="kind in visibleMediaKinds"
              :key="kind.id"
              :to="`/dashboard/media-providers/${kind.id}`"
              @mouseenter="prefetchRoute(`/dashboard/media-providers/${kind.id}`)"
              @focus="prefetchRoute(`/dashboard/media-providers/${kind.id}`)"
              :class="cn('flex items-center gap-3 px-4 py-1 rounded-lg transition-all group', route.path.startsWith(`/dashboard/media-providers/${kind.id}`) ? 'bg-primary/10 text-primary' : 'text-text-muted hover:bg-surface-2 hover:text-text-main')"
              @click="onNavClick"
            >
              <span class="material-symbols-outlined text-[16px] shrink-0">{{ kind.icon }}</span>
              <span class="text-sm min-w-0 flex-1 truncate">{{ kind.label }}</span>
            </RouterLink>
            <RouterLink
              :to="COMBINED_WEB_ITEM.href"
              @mouseenter="prefetchRoute(COMBINED_WEB_ITEM.href)"
              @focus="prefetchRoute(COMBINED_WEB_ITEM.href)"
              :class="cn('flex items-center gap-3 px-4 py-1 rounded-lg transition-all group', route.path.startsWith(COMBINED_WEB_ITEM.href) ? 'bg-primary/10 text-primary' : 'text-text-muted hover:bg-surface-2 hover:text-text-main')"
              @click="onNavClick"
            >
              <span class="material-symbols-outlined text-[16px] shrink-0">{{ COMBINED_WEB_ITEM.icon }}</span>
              <span class="text-sm min-w-0 flex-1 truncate">{{ COMBINED_WEB_ITEM.label }}</span>
            </RouterLink>
          </div>

          <RouterLink
            v-for="item in systemItems"
            :key="item.href"
            :to="item.href"
            @mouseenter="prefetchRoute(item.href)"
            @focus="prefetchRoute(item.href)"
            :aria-current="isActive(item.href) ? 'page' : undefined"
            :class="itemClass(item.href)"
            @click="onNavClick"
          >
            <span :class="iconClass(item.href)">{{ item.icon }}</span>
            <span class="text-[13px] font-medium min-w-0 flex-1 truncate">{{ item.label }}</span>
          </RouterLink>

          <RouterLink
            v-for="item in visibleDebugItems()"
            :key="item.href"
            :to="item.href"
            @mouseenter="prefetchRoute(item.href)"
            @focus="prefetchRoute(item.href)"
            :aria-current="isActive(item.href) ? 'page' : undefined"
            :class="itemClass(item.href)"
            @click="onNavClick"
          >
            <span :class="iconClass(item.href)">{{ item.icon }}</span>
            <span class="text-[13px] font-medium min-w-0 flex-1 truncate">{{ item.label }}</span>
          </RouterLink>

          <a href="https://9remote.cc" target="_blank" rel="noreferrer" class="flex items-center gap-3 px-3 py-1 rounded-lg transition-all group w-full text-text-muted hover:bg-surface-2 hover:text-text-main" @click="onNavClick">
            <span class="material-symbols-outlined text-[18px] shrink-0 group-hover:text-primary transition-colors">computer</span>
            <span class="text-[13px] font-medium min-w-0 flex-1 truncate">9Remote</span>
            <span class="ml-auto shrink-0 text-[10px] font-semibold px-1.5 py-0.5 rounded-[3px] bg-orange-500/15 text-orange-400">HOT</span>
          </a>

          <a href="https://9english.net/" target="_blank" rel="noreferrer" class="flex items-center gap-3 px-3 py-1 rounded-lg transition-all group w-full text-text-muted hover:bg-surface-2 hover:text-text-main" @click="onNavClick">
            <span class="material-symbols-outlined text-[18px] shrink-0 group-hover:text-primary transition-colors">translate</span>
            <span class="text-[13px] font-medium min-w-0 flex-1 truncate">9English</span>
          </a>

          <RouterLink
            to="/dashboard/profile"
            @mouseenter="prefetchRoute('/dashboard/profile')"
            @focus="prefetchRoute('/dashboard/profile')"
            :aria-current="isActive('/dashboard/profile') ? 'page' : undefined"
            :class="itemClass('/dashboard/profile')"
            @click="onNavClick"
          >
            <span :class="iconClass('/dashboard/profile')">settings</span>
            <span class="text-[13px] font-medium min-w-0 flex-1 truncate">Settings</span>
          </RouterLink>
        </div>
      </nav>
    </aside>

    <Teleport to="body">
      <div v-if="isDisconnected" role="alertdialog" aria-modal="true" aria-label="Server status" class="fixed inset-0 z-50 flex items-center justify-center bg-black/80 backdrop-blur-sm p-6">
        <div class="text-center p-8">
          <div class="flex items-center justify-center size-16 rounded-full bg-red-500/20 text-red-500 mx-auto mb-4">
            <span aria-hidden="true" class="material-symbols-outlined text-[32px]">power_off</span>
          </div>
          <h2 class="text-xl font-semibold text-white mb-2">Server Disconnected</h2>
          <p class="text-text-muted mb-6">The proxy server has been stopped.</p>
          <Button variant="secondary" @click="globalThis.location.reload()">Reload Page</Button>
        </div>
      </div>
    </Teleport>
  </div>
</template>
