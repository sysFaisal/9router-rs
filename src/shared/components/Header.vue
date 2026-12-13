<!-- ponytail: port 1:1 dari 9router src/shared/components/Header.js (+ HeaderMenu/HeaderLanguage/DonateModal/ChangelogModal/LanguageSwitcher di-inline sebagai sub-blok di file ini; modal-modal itu sendiri ranah Fase 6 — versi inline di sini cuma shell dialog + fetch sama persis supaya Header jalan tanpa menunggu mereka. Registry provider asal dibangun dari open-sse registry (Fase 4) — di sini ponytail: lookup nama provider detail jatuh ke id mentah sampai registry .js tersedia; judul halaman lain sama persis. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { storeToRefs } from "pinia";
import ProviderIcon from "./ProviderIcon.vue";
import ThemeToggle from "./ThemeToggle.vue";
import Modal from "./Modal.vue";
import { useHeaderSearchStore } from "@/store/headerSearchStore.js";
import { useHeaderFilterStore } from "@/store/headerFilterStore.js";
import { useDialogBehavior } from "@/shared/utils/dialog.js";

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

const displayName = ref("");
const loginMethod = ref("");
const donateOpen = ref(false);

onMounted(async () => {
  let cancelled = false;
  onBeforeUnmount(() => { cancelled = true; });
  try {
    const res = await fetch("/api/auth/status", { cache: "no-store" });
    if (!res.ok) return;
    const data = await res.json();
    if (!cancelled) {
      displayName.value = data?.displayName || data?.samlName || data?.samlEmail || data?.oidcName || data?.oidcEmail || "";
      loginMethod.value = data?.loginMethod || "";
    }
  } catch {
    if (!cancelled) { displayName.value = ""; loginMethod.value = ""; }
  }
});

async function handleLogout() {
  try {
    const res = await fetch("/api/auth/logout", { method: "POST" });
    if (res.ok) window.location.assign("/login");
  } catch (err) {
    console.error("Failed to logout:", err);
  }
}

function onMenu() {
  if (props.onMenuClick) props.onMenuClick();
  emit("menuClick");
}

// --- HeaderFilter / HeaderSearch (sub-komponen asal di Header.js) ---
const headerFilterStore = useHeaderFilterStore();
const { visible: filterVisible, options: filterOptions, value: filterValue } = storeToRefs(headerFilterStore);
const headerSearchStore = useHeaderSearchStore();
const { visible: searchVisible, query: searchQuery, placeholder: searchPlaceholder } = storeToRefs(headerSearchStore);

// --- HeaderMenu (di-inline; ChangelogModal/LanguageSwitcher menyusul Fase 6) ---
const menuOpen = ref(false);
const changelogOpen = ref(false);
const shutdownOpen = ref(false);
const isShuttingDown = ref(false);
const menuRef = ref(null);
const menuPanelRef = ref(null);
const triggerRef = ref(null);
let menuFrame = null;

function closeMenu() { menuOpen.value = false; }

watch(menuOpen, (open) => {
  if (!open) return;
  const handler = (e) => {
    if (menuRef.value && !menuRef.value.contains(e.target)) menuOpen.value = false;
  };
  document.addEventListener("mousedown", handler);
  menuFrame = requestAnimationFrame(() => {
    menuPanelRef.value?.querySelector('[role="menuitem"]')?.focus();
  });
  const onEsc = (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    menuOpen.value = false;
    triggerRef.value?.focus();
  };
  document.addEventListener("keydown", onEsc);
  onBeforeUnmount(() => {
    document.removeEventListener("mousedown", handler);
    document.removeEventListener("keydown", onEsc);
    if (menuFrame) cancelAnimationFrame(menuFrame);
  });
});

function handleMenuKeyDown(event) {
  const items = Array.from(menuPanelRef.value?.querySelectorAll('[role="menuitem"]') || []);
  const index = items.indexOf(document.activeElement);
  if (event.key === "ArrowDown") { event.preventDefault(); items[(index + 1) % items.length]?.focus(); }
  else if (event.key === "ArrowUp") { event.preventDefault(); items[(index - 1 + items.length) % items.length]?.focus(); }
  else if (event.key === "Home") { event.preventDefault(); items[0]?.focus(); }
  else if (event.key === "End") { event.preventDefault(); items[items.length - 1]?.focus(); }
  else if (event.key === "Tab") { menuOpen.value = false; }
}

async function handleShutdown() {
  isShuttingDown.value = true;
  try { await fetch("/api/version/shutdown", { method: "POST" }); } catch {}
  isShuttingDown.value = false;
  shutdownOpen.value = false;
}

// --- HeaderLanguage (flag + locale pref, tanpa LanguageSwitcher modal penuh) ---
const LOCALES = ["en","vi","zh-CN","zh-TW","ja","pt-BR","pt-PT","ko","es","de","fr","he","ar","ru","pl","cs","nl","tr","uk","tl","id","th","km","hi","bn","ur","ro","sv","it","el","hu","fi","da","no","fa"];
const LOCALE_FLAGS = { "en": "🇺🇸","vi": "🇻🇳","zh-CN": "🇨🇳","zh-TW": "🇹🇼","ja": "🇯🇵","pt-BR": "🇧🇷","pt-PT": "🇵🇹","ko": "🇰🇷","es": "🇪🇸","de": "🇩🇪","fr": "🇫🇷","he": "🇮🇱","ar": "🇸🇦","ru": "🇷🇺","pl": "🇵🇱","cs": "🇨🇿","nl": "🇳🇱","tr": "🇹🇷","uk": "🇺🇦","tl": "🇵🇭","id": "🇮🇩","th": "🇹🇭","km": "🇰🇭","hi": "🇮🇳","bn": "🇧🇩","ur": "🇵🇰","ro": "🇷🇴","sv": "🇸🇪","it": "🇮🇹","el": "🇬🇷","hu": "🇭🇺","fi": "🇫🇮","da": "🇩🇰","no": "🇳🇴","fa": "🇮🇷" };
const langOpen = ref(false);
const locale = ref("en");

function getPreferredLocale() {
  try {
    const stored = window.localStorage.getItem("9router.locale");
    if (stored && LOCALES.includes(stored)) return stored;
  } catch {}
  const prefix = "locale=";
  const cookie = document.cookie.split(";").map((p) => p.trim()).find((p) => p.startsWith(prefix));
  try { return cookie ? decodeURIComponent(cookie.slice(prefix.length)) : "en"; } catch { return "en"; }
}
watch(langOpen, (open) => { if (open) locale.value = getPreferredLocale(); });

async function savePreferredLocale(next) {
  const res = await fetch("/api/locale", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ locale: next }) });
  if (!res.ok) throw new Error(`Locale update failed (${res.status})`);
  try { window.localStorage.setItem("9router.locale", next); } catch {}
}
async function pickLocale(next) {
  if (next === locale.value) { langOpen.value = false; return; }
  try { await savePreferredLocale(next); locale.value = next; langOpen.value = false; document.documentElement.lang = next; }
  catch (e) { console.error("Failed to set locale:", e); }
}
const LOCALE_NAMES = { "en": "English","vi": "Tiếng Việt","zh-CN": "简体中文","zh-TW": "繁體中文","ja": "日本語","pt-BR": "Português (Brasil)","pt-PT": "Português (Portugal)","ko": "한국어","es": "Español","de": "Deutsch","fr": "Français","he": "עברית","ar": "العربية","ru": "Русский","pl": "Polski","cs": "Čeština","nl": "Nederlands","tr": "Türkçe","uk": "Українська","tl": "Tagalog","id": "Indonesia","th": "ไทย","km": "ខ្មែរ","hi": "हिन्दी","bn": "বাংলা","ur": "اردو","ro": "Română","sv": "Svenska","it": "Italiano","el": "Ελληνικά","hu": "Magyar","fi": "Suomi","da": "Dansk","no": "Norsk","fa": "فارسی" };

// --- DonateModal (di-inline; fetch sama persis) ---
const GITHUB_CONFIG = { donateUrl: "https://9router.com/api/donate", changelogUrl: "https://raw.githubusercontent.com/decolua/9router/refs/heads/master/CHANGELOG.md" };
const donateData = ref(null);
const donateLoading = ref(false);
const donateError = ref("");
const donatePanelRef = ref(null);
watch(donateOpen, (open) => {
  if (!open || donateData.value) return;
  donateLoading.value = true; donateError.value = "";
  fetch(GITHUB_CONFIG.donateUrl, { cache: "no-store" })
    .then((res) => { if (!res.ok) throw new Error(`HTTP ${res.status}`); return res.json(); })
    .then((json) => { donateData.value = json; })
    .catch((err) => { donateError.value = err.message || "Failed to load"; })
    .finally(() => { donateLoading.value = false; });
});
useDialogBehavior({ isOpen: () => donateOpen.value, onClose: () => { donateOpen.value = false; }, panelRef: donatePanelRef });

// --- ChangelogModal (di-inline; markdown via fetch mentah, ponytail: tanpa lib marked — tampil teks dulu) ---
const changelogHtml = ref("");
const changelogLoading = ref(false);
const changelogError = ref("");
const changelogPanelRef = ref(null);
watch(changelogOpen, (open) => {
  if (!open || changelogHtml.value) return;
  changelogLoading.value = true; changelogError.value = "";
  fetch(GITHUB_CONFIG.changelogUrl)
    .then((res) => { if (!res.ok) throw new Error(`HTTP ${res.status}`); return res.text(); })
    .then((md) => { changelogHtml.value = md; })
    .catch((err) => { changelogError.value = err.message || "Failed to load"; })
    .finally(() => { changelogLoading.value = false; });
});
useDialogBehavior({ isOpen: () => changelogOpen.value, onClose: () => { changelogOpen.value = false; }, panelRef: changelogPanelRef });
const langPanelRef = ref(null);
useDialogBehavior({ isOpen: () => langOpen.value, onClose: () => { langOpen.value = false; }, panelRef: langPanelRef });
</script>

<template>
  <header class="shrink-0 flex items-center justify-between gap-3 px-4 lg:px-6 py-2 z-20">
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

    <div class="flex flex-col min-w-0 flex-1">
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
      <div
        v-if="displayName && (loginMethod === 'OIDC' || loginMethod === 'SAML')"
        class="hidden sm:flex h-9 items-center max-w-[220px] px-3 rounded-full lg-inset text-xs text-text-muted truncate"
        :title="displayName"
      >
        <span aria-hidden="true" class="material-symbols-outlined mr-1.5 text-primary" style="font-size: 14px">person</span>
        <span class="truncate">{{ displayName }}</span>
        <span class="ml-2 shrink-0 rounded-full bg-primary/10 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-primary">{{ loginMethod }}</span>
      </div>

      <div v-if="filterVisible" class="relative w-[120px] sm:w-[140px]">
        <select
          :value="filterValue"
          aria-label="Filter"
          class="w-full h-9 pl-3 rounded-full lg-inset appearance-none text-sm text-text-main cursor-pointer focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40 transition-all"
          @change="headerFilterStore.setValue($event.target.value)"
        >
          <option v-for="option in filterOptions" :key="option.value" :value="option.value">{{ option.label }}</option>
        </select>
      </div>

      <div v-if="searchVisible" class="relative w-[160px] sm:w-[220px]">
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
        <button
          type="button"
          class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
          title="Language"
          aria-label="Change language"
          aria-haspopup="dialog"
          :aria-expanded="langOpen"
          data-i18n-skip="true"
          @click="langOpen = true"
        >
          <span class="text-lg leading-none">{{ LOCALE_FLAGS[locale] || "🌐" }}</span>
        </button>

        <div class="relative" ref="menuRef">
          <button
            ref="triggerRef"
            type="button"
            class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
            title="Menu"
            aria-label="Open menu"
            aria-haspopup="menu"
            :aria-expanded="menuOpen"
            aria-controls="app-menu"
            @click="menuOpen = !menuOpen"
          >
            <span aria-hidden="true" class="material-symbols-outlined" style="font-size: 18px">grid_view</span>
          </button>
          <div
            v-if="menuOpen"
            ref="menuPanelRef"
            id="app-menu"
            class="absolute right-0 top-full mt-2 w-60 lg-menu rounded-[16px] z-50 lg-materialize origin-top-right overflow-hidden p-1.5"
            role="menu"
            aria-label="App menu"
            @keydown="handleMenuKeyDown"
          >
            <button type="button" role="menuitem" class="flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-text-main hover:bg-white/50 dark:hover:bg-white/8" @click="closeMenu(); changelogOpen = true">
              <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">history</span>
              <span class="flex-1 text-left">Change Log</span>
            </button>
            <div role="separator" class="my-1 h-px bg-border-subtle" />
            <button type="button" role="menuitem" class="flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-red-700 dark:text-red-400 hover:bg-red-500/10" @click="closeMenu(); shutdownOpen = true">
              <span aria-hidden="true" class="material-symbols-outlined text-[18px]">power_settings_new</span>
              <span class="flex-1 text-left">Shutdown</span>
            </button>
            <button type="button" role="menuitem" class="flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors text-red-700 dark:text-red-400 hover:bg-red-500/10" @click="closeMenu(); handleLogout()">
              <span aria-hidden="true" class="material-symbols-outlined text-[18px]">logout</span>
              <span class="flex-1 text-left">Logout</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- DonateModal (inline) -->
    <div v-if="donateOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div class="absolute inset-0 lg-scrim" @click="donateOpen = false" />
      <div ref="donatePanelRef" role="dialog" aria-modal="true" aria-label="Support 9Router" tabindex="-1" class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]">
        <div class="flex items-center justify-between p-3 border-b border-border">
          <h2 class="text-lg font-semibold text-text-main flex items-center gap-2">
            <span class="material-symbols-outlined text-pink-500">volunteer_activism</span>
            {{ donateData?.title || "Support 9Router" }}
          </h2>
          <button type="button" class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors" aria-label="Close" @click="donateOpen = false">
            <span class="material-symbols-outlined text-[20px]">close</span>
          </button>
        </div>
        <div class="p-6 overflow-y-auto flex-1">
          <div v-if="donateLoading" class="flex items-center justify-center py-10 text-text-muted">
            <span class="material-symbols-outlined animate-spin mr-2">progress_activity</span> Loading...
          </div>
          <div v-else-if="donateError" class="text-red-500 py-4">Failed to load donate info: {{ donateError }}</div>
          <template v-else-if="donateData">
            <p v-if="donateData.message" class="text-text-muted text-sm mb-6 text-center">{{ donateData.message }}</p>
            <div class="grid grid-cols-1 sm:grid-cols-3 gap-4">
              <div v-for="ch in donateData.channels" :key="ch.id" class="flex flex-col items-center p-4 rounded-[18px] lg-inset hover:border-pink-500/40 transition-colors">
                <div class="w-12 h-12 rounded-full flex items-center justify-center mb-3" :style="{ backgroundColor: `${ch.color}20`, color: ch.color }">
                  <span class="material-symbols-outlined text-[26px]">{{ ch.icon }}</span>
                </div>
                <div class="font-semibold text-text-main mb-1">{{ ch.label }}</div>
                <div v-if="ch.description" class="text-xs text-text-muted mb-3 text-center">{{ ch.description }}</div>
                <img v-if="ch.qr" :src="ch.qr" :alt="`${ch.label} QR`" class="w-full max-w-[180px] aspect-square object-contain rounded-lg bg-white p-1" loading="lazy" decoding="async" />
                <a v-if="ch.url" :href="ch.url" target="_blank" rel="noopener noreferrer" class="mt-3 inline-flex items-center gap-1 px-3 py-1.5 rounded-lg text-sm font-medium text-white hover:opacity-90 transition-opacity" :style="{ backgroundColor: ch.color }">Open <span class="material-symbols-outlined text-[16px]">open_in_new</span></a>
              </div>
            </div>
          </template>
        </div>
      </div>
    </div>

    <!-- ChangelogModal (inline) -->
    <div v-if="changelogOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4">
      <div class="absolute inset-0 lg-scrim" @click="changelogOpen = false" />
      <div ref="changelogPanelRef" role="dialog" aria-modal="true" aria-label="Change Log" tabindex="-1" class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-3xl flex flex-col max-h-[85vh]">
        <div class="flex items-center justify-between p-3 border-b border-border">
          <h2 class="text-lg font-semibold text-text-main">Change Log</h2>
          <button type="button" class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors" aria-label="Close" @click="changelogOpen = false">
            <span class="material-symbols-outlined text-[20px]">close</span>
          </button>
        </div>
        <div class="p-6 overflow-y-auto flex-1">
          <div v-if="changelogLoading" class="flex items-center justify-center py-10 text-text-muted">
            <span class="material-symbols-outlined animate-spin mr-2">progress_activity</span> Loading...
          </div>
          <div v-else-if="changelogError" class="text-red-500 py-4">Failed to load changelog: {{ changelogError }}</div>
          <pre v-else-if="changelogHtml" class="changelog-body text-text-main whitespace-pre-wrap text-sm">{{ changelogHtml }}</pre>
        </div>
      </div>
    </div>

    <!-- LanguageSwitcher (inline) -->
    <div v-if="langOpen" class="fixed inset-0 z-50 flex items-center justify-center p-4" data-i18n-skip="true">
      <div class="absolute inset-0 lg-scrim" @click="langOpen = false" />
      <div ref="langPanelRef" role="dialog" aria-modal="true" aria-label="Select Language" tabindex="-1" class="relative w-full lg-glass-strong rounded-[28px] lg-materialize max-w-2xl flex flex-col max-h-[80vh]">
        <div class="flex items-center justify-between p-3 border-b border-border">
          <h2 class="text-lg font-semibold text-text-main">Select Language</h2>
          <button type="button" class="p-2.5 rounded-full text-text-muted hover:bg-white/45 dark:hover:bg-white/8 transition-colors" aria-label="Close" @click="langOpen = false">
            <span class="material-symbols-outlined text-[20px]">close</span>
          </button>
        </div>
        <div class="p-6 overflow-y-auto flex-1">
          <div class="grid grid-cols-[repeat(auto-fill,minmax(100px,1fr))] gap-2">
            <button
              v-for="item in LOCALES"
              :key="item"
              type="button"
              :aria-pressed="locale === item"
              :class="`flex flex-col items-center justify-start gap-1 px-2 py-3 rounded-lg text-xs font-medium transition-colors w-full ${locale === item ? 'bg-primary/15 text-primary ring-2 ring-primary' : 'text-text-main hover:bg-black/5 dark:hover:bg-white/5'}`"
              :title="LOCALE_NAMES[item] || item"
              @click="pickLocale(item)"
            >
              <span class="text-2xl">{{ LOCALE_FLAGS[item] || "🌐" }}</span>
              <span class="text-center leading-tight line-clamp-2 h-8 flex items-center">{{ LOCALE_NAMES[item] || item }}</span>
              <span v-if="locale === item" class="material-symbols-outlined text-sm">check</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <Modal
      :is-open="shutdownOpen"
      title="Close Proxy"
      @close="shutdownOpen = false"
      @update:is-open="shutdownOpen = $event"
    >
      <p class="text-text-muted">Are you sure you want to close the proxy server?</p>
      <template #footer>
        <button type="button" class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] text-text-muted hover:bg-black/[0.04] dark:hover:bg-white/[0.06] hover:text-text-main h-9 px-4 text-sm rounded-full" :disabled="isShuttingDown" @click="shutdownOpen = false">Cancel</button>
        <button type="button" class="lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] bg-red-600 hover:bg-red-700 text-white disabled:bg-surface-3 disabled:text-text-muted h-9 px-4 text-sm rounded-full" :loading="isShuttingDown" @click="handleShutdown">{{ isShuttingDown ? "Closing..." : "Close" }}</button>
      </template>
    </Modal>
  </header>
</template>
