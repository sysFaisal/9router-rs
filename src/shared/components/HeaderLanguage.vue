<!-- ponytail: port 1:1 dari 9router src/shared/components/HeaderLanguage.js. Pilihan bahasa hanya state lokal (getPreferredLocale hanya baca preferensi lokal); tanpa panggilan jaringan. -->
<script setup>
import { ref, watch } from "vue";
import LanguageSwitcher from "@/shared/components/LanguageSwitcher.vue";
import { getPreferredLocale } from "@/i18n/preference.js";

// ponytail: flag emoji per-locale adalah enum UI lokal (bukan data sesi); tidak ada endpoint katalognya.
const LOCALE_FLAGS_UI = {
  en: "🇺🇸",
  "vi": "🇻🇳",
  "zh-CN": "🇨🇳",
  "zh-TW": "🇹🇼",
  ja: "🇯🇵",
  "pt-BR": "🇧🇷",
  "pt-PT": "🇵🇹",
  ko: "🇰🇷",
  es: "🇪🇸",
  de: "🇩🇪",
  fr: "🇫🇷",
  he: "🇮🇱",
  ar: "🇸🇦",
  ru: "🇷🇺",
  pl: "🇵🇱",
  cs: "🇨🇿",
  nl: "🇳🇱",
  tr: "🇹🇷",
  uk: "🇺🇦",
  tl: "🇵🇭",
  id: "🇮🇩",
  th: "🇹🇭",
  km: "🇰🇭",
  hi: "🇮🇳",
  bn: "🇧🇩",
  ur: "🇵🇰",
  ro: "🇷🇴",
  sv: "🇸🇪",
  it: "🇮🇹",
  el: "🇬🇷",
  hu: "🇭🇺",
  fi: "🇫🇮",
  da: "🇩🇰",
  no: "🇳🇴",
  fa: "🇮🇷",
};

const open = ref(false);
const locale = ref("en");

watch(open, (value) => {
  if (value) locale.value = getPreferredLocale();
});
</script>

<template>
  <button
    type="button"
    class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
    title="Language"
    aria-label="Change language"
    aria-haspopup="dialog"
    :aria-expanded="open"
    data-i18n-skip="true"
    @click="open = true"
  >
    <span class="text-lg leading-none">{{ LOCALE_FLAGS_UI[locale] || "🌐" }}</span>
  </button>

  <LanguageSwitcher
    hide-trigger
    :is-open="open"
    @close="
      (next) => {
        open = false;
        locale = next;
      }
    "
  />
</template>
