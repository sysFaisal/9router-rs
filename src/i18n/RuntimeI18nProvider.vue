<!-- ponytail: port 1:1 dari 9router src/i18n/RuntimeI18nProvider.js.
     React useEffect/useReducer/usePathname → onMounted/onBeforeUnmount +
     vue-router watch; provide locale + t ke subtree (provide/inject).
     Runtime DOM (runtime.js) tidak diubah perilakunya. -->
<script setup>
import { onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { initRuntimeI18n, onLocaleChange, reloadTranslations, translate } from "./runtime.js";
import { getPreferredLocale } from "./preference.js";

const route = useRoute();
const locale = ref(getPreferredLocale());

// Re-render once translations land and whenever the locale changes, so
// translate() calls inside components pick up the loaded dictionary.
let active = true;
let unsubscribe = () => {};
onMounted(() => {
  initRuntimeI18n().then(() => {
    if (active) locale.value = getPreferredLocale();
  }).catch(() => {});
  document.documentElement.lang = getPreferredLocale();
  unsubscribe = onLocaleChange(() => {
    if (active) locale.value = getPreferredLocale();
  });
});
onBeforeUnmount(() => {
  active = false;
  unsubscribe();
});

// Re-process DOM when route changes
watch(
  () => route.path,
  (pathname) => {
    if (pathname) {
      // Double RAF to ensure Vue has committed changes to DOM
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          reloadTranslations();
        });
      });
    }
  },
);

// provide locale + t ke subtree
provide("i18nLocale", locale);
provide("i18nT", (text) => translate(text));
</script>

<template>
  <slot />
</template>
