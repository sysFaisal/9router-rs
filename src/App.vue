<script setup>
import RuntimeI18nProvider from "./i18n/RuntimeI18nProvider.vue";
import RootLayout from "./app/layout.vue";
</script>

<template>
  <RuntimeI18nProvider>
    <RootLayout />
  </RuntimeI18nProvider>
</template>
