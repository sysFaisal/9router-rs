<!-- ponytail: port 1:1 dari 9router src/shared/components/ThemeProvider.js. Wrapper tema: initTheme lokal saja, tanpa side-effect jaringan. -->
<script setup>
import { onMounted } from "vue";
import useThemeStore from "@/store/themeStore.js";

onMounted(() => {
  useThemeStore().initTheme();
});
</script>

<template>
  <slot />
</template>
