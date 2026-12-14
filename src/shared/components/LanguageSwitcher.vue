<!-- ponytail: port 1:1 dari 9router src/shared/components/LanguageSwitcher.js. Pilihan bahasa hanya state lokal + emit (controlled: close(locale); uncontrolled: update:isOpen + change(locale)); tanpa panggilan jaringan dan tanpa ganti documentElement.lang. Modal memakai Modal shared terport + Teleport; perilaku dialog (Escape/focus/scroll-lock) dari useDialogBehavior bawaan Modal. -->
<script setup>
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import { LOCALES } from "@/i18n/config.js";
import { getPreferredLocale } from "@/i18n/preference.js";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  className: { type: String, default: "" },
  isOpen: { type: Boolean, default: undefined },
  hideTrigger: { type: Boolean, default: false },
});

const emit = defineEmits(["close", "update:isOpen", "change"]);

// Locale display names and flags - will be translated by runtime i18n
const getLocaleInfo = (locale) => {
  const locales = {
    en: { name: "English", flag: "🇺🇸" },
    "vi": { name: "Tiếng Việt", flag: "🇻🇳" },
    "zh-CN": { name: "简体中文", flag: "🇨🇳" },
    "zh-TW": { name: "繁體中文", flag: "🇹🇼" },
    ja: { name: "日本語", flag: "🇯🇵" },
    "pt-BR": { name: "Português (Brasil)", flag: "🇧🇷" },
    "pt-PT": { name: "Português (Portugal)", flag: "🇵🇹" },
    ko: { name: "한국어", flag: "🇰🇷" },
    es: { name: "Español", flag: "🇪🇸" },
    de: { name: "Deutsch", flag: "🇩🇪" },
    fr: { name: "Français", flag: "🇫🇷" },
    he: { name: "עברית", flag: "🇮🇱" },
    ar: { name: "العربية", flag: "🇸🇦" },
    ru: { name: "Русский", flag: "🇷🇺" },
    pl: { name: "Polski", flag: "🇵🇱" },
    cs: { name: "Čeština", flag: "🇨🇿" },
    nl: { name: "Nederlands", flag: "🇳🇱" },
    tr: { name: "Türkçe", flag: "🇹🇷" },
    uk: { name: "Українська", flag: "🇺🇦" },
    tl: { name: "Tagalog", flag: "🇵🇭" },
    id: { name: "Indonesia", flag: "🇮🇩" },
    th: { name: "ไทย", flag: "🇹🇭" },
    km: { name: "ខ្មែរ", flag: "🇰🇭" },
    hi: { name: "हिन्दी", flag: "🇮🇳" },
    bn: { name: "বাংলা", flag: "🇧🇩" },
    ur: { name: "اردو", flag: "🇵🇰" },
    ro: { name: "Română", flag: "🇷🇴" },
    sv: { name: "Svenska", flag: "🇸🇪" },
    it: { name: "Italiano", flag: "🇮🇹" },
    el: { name: "Ελληνικά", flag: "🇬🇷" },
    hu: { name: "Magyar", flag: "🇭🇺" },
    fi: { name: "Suomi", flag: "🇫🇮" },
    da: { name: "Dansk", flag: "🇩🇰" },
    no: { name: "Norsk", flag: "🇳🇴" },
    fa: { name: "فارسی", flag: "🇮🇷" },
  };
  return locales[locale] || { name: locale, flag: "🌐" };
};

const locale = ref("en");
const internalOpen = ref(false);

const isControlled = computed(() => typeof props.isOpen === "boolean");
const open = computed(() => (isControlled.value ? props.isOpen : internalOpen.value));

function setOpen(value, nextLocale = locale.value) {
  if (isControlled.value) {
    if (!value) emit("close", nextLocale);
    else emit("update:isOpen", true);
  } else {
    internalOpen.value = value;
    emit("update:isOpen", value);
  }
}

function closeWithLocale(nextLocale = locale.value) {
  setOpen(false, nextLocale);
}

locale.value = getPreferredLocale();

// ponytail: pilihan bahasa hanya state lokal + emit; tanpa panggilan jaringan.
function handleSetLocale(nextLocale) {
  if (nextLocale === locale.value) return;
  locale.value = nextLocale;
  emit("change", nextLocale);
  closeWithLocale(nextLocale);
}

watch(
  open,
  (value) => {
    if (value) locale.value = getPreferredLocale();
  },
);
</script>

<template>
  <div :class="className">
    <button
      v-if="!hideTrigger"
      type="button"
      class="flex items-center gap-2 px-3 py-2 rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-colors"
      title="Language"
      aria-label="Change language"
      aria-haspopup="dialog"
      :aria-expanded="open"
      data-i18n-skip="true"
      @click="setOpen(!open)"
    >
      <span class="material-symbols-outlined text-[20px]">language</span>
      <span class="text-sm font-medium">{{ getLocaleInfo(locale).name }}</span>
      <span class="text-lg">{{ getLocaleInfo(locale).flag }}</span>
    </button>

    <Teleport to="body">
      <Modal
        :is-open="open"
        title="Select Language"
        size="xl"
        class-name="max-w-2xl flex flex-col max-h-[80vh]"
        @update:is-open="setOpen($event)"
        @close="closeWithLocale()"
      >
        <div class="p-6 overflow-y-auto flex-1" data-i18n-skip="true">
          <div class="grid grid-cols-[repeat(auto-fill,minmax(100px,1fr))] gap-2">
            <button
              v-for="item in LOCALES"
              :key="item"
              type="button"
              :aria-pressed="locale === item"
              :class="
                cn(
                  'flex flex-col items-center justify-start gap-1 px-2 py-3 rounded-lg text-xs font-medium transition-colors w-full',
                  locale === item ? 'bg-primary/15 text-primary ring-2 ring-primary' : 'text-text-main hover:bg-black/5 dark:hover:bg-white/5',
                )
              "
              :title="getLocaleInfo(item).name"
              @click="handleSetLocale(item)"
            >
              <span class="text-2xl">{{ getLocaleInfo(item).flag }}</span>
              <span class="text-center leading-tight line-clamp-2 h-8 flex items-center">{{ getLocaleInfo(item).name }}</span>
              <span v-if="locale === item" class="material-symbols-outlined text-sm">check</span>
            </button>
          </div>
        </div>
      </Modal>
    </Teleport>
  </div>
</template>
