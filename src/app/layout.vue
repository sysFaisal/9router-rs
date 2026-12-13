<!-- ponytail: port dari 9router src/app/layout.js. <html>/<head>/metadata asal tidak bisa di SFC — dipindah ke index.html (pre-paint theme + fonts-loaded script sama persis). ThemeProvider -> useThemeStore().initTheme(). RuntimeI18nProvider asal (DOM translation runtime) belum diport — stub: set lang dari preferensi + no-op reload sampai runtime Fase 6/7 jadi. Google Analytics dibuang (tidak ada di SPA statis). -->
<script setup>
import { onMounted } from "vue";
import useThemeStore from "@/store/themeStore.js";

onMounted(() => {
  useThemeStore().initTheme();
  try {
    const stored = window.localStorage.getItem("9router.locale");
    if (stored) document.documentElement.lang = stored;
  } catch {}
});
</script>

<template>
  <div class="font-sans antialiased">
    <RouterView />
  </div>
</template>
