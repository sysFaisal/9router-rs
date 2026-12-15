<!-- ponytail: port 1:1 dari 9router src/shared/components/Header.js. HeaderMenu/HeaderLanguage/DonateModal/ChangelogModal kini komponen shared sungguhan (@/shared/components/*.vue); modal hanya dibuka/ditutup lokal di sini. Registry provider asal dibangun dari open-sse registry (Fase 4) — lookup nama provider detail jatuh ke id mentah sampai registry .js tersedia; judul halaman lain sama persis. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import { storeToRefs } from "pinia";
import ProviderIcon from "@/shared/components/ProviderIcon.vue";
import ThemeToggle from "@/shared/components/ThemeToggle.vue";
import HeaderMenu from "@/shared/components/HeaderMenu.vue";
import HeaderLanguage from "@/shared/components/HeaderLanguage.vue";
import DonateModal from "@/shared/components/DonateModal.vue";
import ChangelogModal from "@/shared/components/ChangelogModal.vue";
import { useHeaderSearchStore } from "@/store/headerSearchStore.js";
import { useHeaderFilterStore } from "@/store/headerFilterStore.js";

// MEDIA_PROVIDER_KINDS: salin dari 9router src/shared/constants/providers.js:75-86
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

// ponytail: AI_PROVIDERS/OAUTH/APIKEY asal dari registry open-sse (Fase 4). Sampai registry .js tersedia, detail provider tampilkan id mentah (sama seperti fallback asal `provider?.name || providerId`).
const AI_PROVIDERS = {};
const OAUTH_PROVIDERS = {};
const APIKEY_PROVIDERS = {};
function getProviderIconSrc(providerId) {
  if (!providerId) return null;
  return `/providers/${String(providerId).toLowerCase()}.png`;
}

// ponytail: translate() asal = runtime i18n DOM (src/i18n/runtime.js, Fase 6/7). Identitas untuk sekarang.
function translate(text) { return text; }

const getPageInfo = (pathname) => {
  if (!pathname) return { title: "", description: "", breadcrumbs: [] };

  const mediaDetailMatch = pathname.match(/\/media-providers\/([^/]+)\/([^/]+)$/);
  if (mediaDetailMatch) {
    const kindId = mediaDetailMatch[1];
    const providerId = mediaDetailMatch[2];
    const kindConfig = MEDIA_PROVIDER_KINDS.find((k) => k.id === kindId);
    const provider = AI_PROVIDERS[providerId];
    return {
      title: provider?.name || providerId,
      description: "",
      breadcrumbs: [
        { label: "Media Providers", href: `/dashboard/media-providers/${kindId}` },
        { label: kindConfig?.label || kindId, href: `/dashboard/media-providers/${kindId}` },
        { label: provider?.name || providerId, image: getProviderIconSrc(providerId) },
      ],
    };
  }

  const mediaKindMatch = pathname.match(/\/media-providers\/([^/]+)$/);
  if (mediaKindMatch) {
    const kindId = mediaKindMatch[1];
    const kindConfig = MEDIA_PROVIDER_KINDS.find((k) => k.id === kindId);
    return {
      title: kindConfig?.label || kindId,
      description: `Manage your ${kindConfig?.label || kindId} providers`,
      icon: kindConfig?.icon || "perm_media",
      breadcrumbs: [],
    };
  }

  const providerMatch = pathname.match(/\/providers\/([^/]+)$/);
  if (providerMatch) {
    const providerId = providerMatch[1];
    const providerInfo = OAUTH_PROVIDERS[providerId] || APIKEY_PROVIDERS[providerId];
    if (providerInfo) {
      return {
        title: providerInfo.name,
        description: "",
        breadcrumbs: [
          { label: "Providers", href: "/dashboard/providers" },
          { label: providerInfo.name, image: getProviderIconSrc(providerInfo.id) },
        ],
      };
    }
  }

  if (pathname.includes("/providers") && !pathname.includes("/media-providers"))
    return { title: "Providers", description: "Manage your AI provider connections", icon: "dns", breadcrumbs: [] };
  if (pathname.includes("/combos"))
    return { title: "Combos", description: "Model combos with fallback", icon: "layers", breadcrumbs: [] };
  if (pathname.includes("/usage"))
    return { title: "Usage & Analytics", description: "Monitor your API usage, token consumption, and request logs", icon: "bar_chart", breadcrumbs: [] };
  if (pathname.includes("/auth-files"))
    return { title: "Auth Files", description: "Map provider credentials stored in the local database", icon: "vpn_key", breadcrumbs: [] };
  if (pathname.includes("/quota"))
    return { title: "Quota Tracker", description: "Track and manage your API quota limits", icon: "data_usage", breadcrumbs: [] };
  if (pathname.includes("/mitm"))
    return { title: "MITM Proxy", description: "Intercept CLI tool traffic and route through 9Router", icon: "security", breadcrumbs: [] };
  if (pathname.includes("/token-saver"))
    return { title: "Token Saver", description: "Compress prompts and outputs to save tokens", icon: "savings", breadcrumbs: [] };
  if (pathname.includes("/cli-tools"))
    return { title: "CLI Tools", description: "Configure CLI tools", icon: "terminal", breadcrumbs: [] };
  if (pathname.includes("/proxy-pools"))
    return { title: "Proxy Pools", description: "Manage your proxy pool configurations", icon: "lan", breadcrumbs: [] };
  if (pathname.includes("/skills"))
    return { title: "Agent Skills", description: "Copy a link and paste to your AI to use 9Router — no install needed", icon: "extension", breadcrumbs: [] };
  if (pathname.includes("/endpoint"))
    return { title: "Endpoint", description: "API endpoint configuration", icon: "api", breadcrumbs: [] };
  if (pathname.includes("/settings/pricing"))
    return { title: "Pricing", description: "Configure pricing rates for cost tracking", icon: "payments", breadcrumbs: [] };
  if (pathname.includes("/profile"))
    return { title: "Settings", description: "Manage your preferences", icon: "settings", breadcrumbs: [] };
  if (pathname.includes("/translator"))
    return { title: "Translator", description: "Debug translation flow between formats", icon: "translate", breadcrumbs: [] };
  if (pathname.includes("/console-log"))
    return { title: "Console Log", description: "Live server console output", icon: "monitor", breadcrumbs: [] };
  if (pathname === "/dashboard")
    return { title: "Endpoint", description: "API endpoint configuration", icon: "api", breadcrumbs: [] };
  return { title: "", description: "", breadcrumbs: [] };
};

const props = defineProps({
  onMenuClick: { type: Function, default: undefined },
  showMenuButton: { type: Boolean, default: true },
});
const emit = defineEmits(["menuClick"]);

const route = useRoute();
const pathname = computed(() => route.path);
const pageInfo = computed(() => getPageInfo(pathname.value));
const title = computed(() => pageInfo.value.title);
const description = computed(() => pageInfo.value.description);
const icon = computed(() => pageInfo.value.icon);
const breadcrumbs = computed(() => pageInfo.value.breadcrumbs);

// ponytail: identitas dari GET /api/auth/status nyata (displayName/loginMethod);
// kosong sampai fetch selesai; error ditampilkan apa adanya via title atribut.
const displayName = ref("");
const loginMethod = ref("");
const authError = ref("");
onMounted(async () => {
  try {
    const res = await fetch("/api/auth/status", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    displayName.value = typeof data?.displayName === "string" ? data.displayName : "";
    loginMethod.value = typeof data?.loginMethod === "string" ? data.loginMethod : "";
  } catch (e) { authError.value = e?.message || "Failed to load session status"; }
});

async function handleLogout() {
  try {
    const res = await fetch("/api/auth/logout", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (typeof window !== "undefined") window.location.href = "/login";
  } catch (e) { authError.value = e?.message || "Logout failed"; }
}

const donateOpen = ref(false);
const changelogOpen = ref(false);

function onMenu() {
  if (props.onMenuClick) props.onMenuClick();
  emit("menuClick");
}

// --- HeaderFilter / HeaderSearch (sub-komponen asal di Header.js) ---
const headerFilterStore = useHeaderFilterStore();
const { visible: filterVisible, options: filterOptions, value: filterValue } = storeToRefs(headerFilterStore);
const headerSearchStore = useHeaderSearchStore();
const { visible: searchVisible, query: searchQuery, placeholder: searchPlaceholder } = storeToRefs(headerSearchStore);
</script>

<template>
  <header class="shrink-0 flex flex-wrap items-center justify-between gap-x-3 gap-y-2 px-4 lg:px-6 py-2 z-20">
    <div class="flex items-center gap-3 lg:hidden shrink-0">
      <button
        v-if="showMenuButton"
        type="button"
        class="p-2 -ml-2 rounded-full text-text-main hover:text-primary hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
        aria-label="Open navigation"
        @click="onMenu"
      >
        <span class="material-symbols-outlined">menu</span>
      </button>
    </div>

    <div class="flex flex-col min-w-[120px] flex-1">
      <div v-if="breadcrumbs.length > 0" class="flex items-center gap-1.5 sm:gap-2 min-w-0">
        <div
          v-for="(crumb, index) in breadcrumbs"
          :key="`${crumb.label}-${crumb.href || 'current'}`"
          :class="`items-center gap-1.5 sm:gap-2 min-w-0 ${index < breadcrumbs.length - 1 ? 'hidden sm:flex shrink-0' : 'flex flex-1'}`"
        >
          <span v-if="index > 0" class="material-symbols-outlined text-text-muted text-base hidden sm:inline">chevron_right</span>
          <RouterLink
            v-if="crumb.href"
            :to="crumb.href"
            class="text-text-muted hover:text-primary transition-colors truncate"
          >{{ crumb.label }}</RouterLink>
          <div v-else class="flex items-center gap-1.5 sm:gap-2 min-w-0">
            <ProviderIcon
              v-if="crumb.image"
              :src="crumb.image"
              :alt="crumb.label"
              :size="28"
              class="object-contain rounded max-w-[24px] max-h-[24px] sm:max-w-[28px] sm:max-h-[28px] shrink-0"
              :fallback-text="crumb.label.slice(0, 2).toUpperCase()"
            />
            <h1 class="text-base lg:text-2xl font-semibold text-text-main tracking-tight truncate">{{ translate(crumb.label) }}</h1>
          </div>
        </div>
      </div>
      <div v-else-if="title">
        <div class="flex items-center gap-2">
          <span v-if="icon" class="material-symbols-outlined text-primary text-xl lg:text-2xl">{{ icon }}</span>
          <h1 class="text-base lg:text-2xl font-semibold tracking-tight truncate">{{ translate(title) }}</h1>
        </div>
        <p v-if="description" class="hidden lg:block text-sm text-text-muted truncate">{{ translate(description) }}</p>
      </div>
    </div>

    <div class="flex items-center gap-1.5 shrink-0">
      <span v-if="authError" role="alert" :title="authError" class="hidden min-[900px]:block text-xs text-red-500 max-w-40 truncate">{{ authError }}</span>
      <div v-else-if="displayName && (loginMethod === 'OIDC' || loginMethod === 'SAML')"
        class="hidden sm:flex h-9 items-center max-w-[220px] px-3 rounded-full lg-inset text-xs text-text-muted truncate"
        :title="displayName"
      >
        <span aria-hidden="true" class="material-symbols-outlined mr-1.5 text-primary" style="font-size: 14px">person</span>
        <span class="truncate">{{ displayName }}</span>
        <span class="ml-2 shrink-0 rounded-full bg-primary/10 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-primary">{{ loginMethod }}</span>
      </div>

      <div v-if="filterVisible" class="relative w-[110px] sm:w-[130px] lg:w-[140px]">
        <select
          :value="filterValue"
          aria-label="Filter"
          class="w-full h-9 pl-3 rounded-full lg-inset appearance-none text-sm text-text-main cursor-pointer focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all"
          @change="headerFilterStore.setValue($event.target.value)"
        >
          <option v-for="option in filterOptions" :key="option.value" :value="option.value">{{ option.label }}</option>
        </select>
      </div>

      <div v-if="searchVisible" class="relative w-[140px] min-[900px]:w-[180px] lg:w-[220px]">
        <span class="material-symbols-outlined absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" style="font-size: 18px">search</span>
        <input
          type="text"
          :value="searchQuery"
          :placeholder="searchPlaceholder"
          aria-label="Search"
          class="w-full h-9 pl-8 pr-8 rounded-full lg-inset text-sm text-text-main placeholder:text-text-muted/70 focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all"
          @input="headerSearchStore.setQuery($event.target.value)"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute right-1 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-main p-0.5 rounded"
          aria-label="Clear search"
          @click="headerSearchStore.setQuery('')"
        >
          <span class="material-symbols-outlined" style="font-size: 16px">close</span>
        </button>
      </div>

      <button
        type="button"
        class="hidden sm:flex h-9 items-center gap-1.5 px-3.5 rounded-full lg-inset text-sm font-medium text-text-muted transition-colors hover:text-text-main"
        aria-label="Donate"
        @click="donateOpen = true"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-brand-500" style="font-size: 18px">volunteer_activism</span>
        <span class="hidden sm:inline">Donate</span>
      </button>

      <div class="flex h-9 items-center gap-0.5 rounded-full lg-inset p-0.5">
        <ThemeToggle />
        <HeaderLanguage />

        <HeaderMenu :on-logout="handleLogout">
          <template #changelog="{ close }">
            <button type="button" role="menuitem" class="flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-text-main hover:bg-white/50 dark:hover:bg-white/8" @click="close(); changelogOpen = true">
              <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">history</span>
              <span class="flex-1 text-left">Change Log</span>
            </button>
          </template>
        </HeaderMenu>
      </div>
    </div>

    <DonateModal :is-open="donateOpen" @close="donateOpen = false" @update:is-open="donateOpen = $event" />

    <ChangelogModal :is-open="changelogOpen" @close="changelogOpen = false" @update:is-open="changelogOpen = $event" />

  </header>
</template>
