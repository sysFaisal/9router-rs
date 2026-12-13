<!-- ponytail: port dari 9router src/app/layout.js. <html>/<head>/metadata asal tidak bisa di SFC — dipindah ke index.html (pre-paint theme + fonts-loaded script sama persis). ThemeProvider -> useThemeStore().initTheme(). RuntimeI18nProvider asal dipasang di src/App.vue (root SPA ini tidak ter-mount via layout.vue) — lihat src/i18n/RuntimeI18nProvider.vue. Google Analytics dibuang (tidak ada di SPA statis). -->
<script setup>
import { onMounted } from "vue";
import useThemeStore from "@/store/themeStore.js";

onMounted(() => {
  useThemeStore().initTheme();
});
</script>

<template>
  <div class="font-sans antialiased">
    <RouterView />
  </div>
</template>
