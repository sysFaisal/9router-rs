<!-- ponytail: port 1:1 dari 9router src/shared/components/layouts/AuthLayout.js -->
<script setup>
import ThemeToggle from "../ThemeToggle.vue";
</script>

<template>
  <div class="min-h-screen flex flex-col relative bg-bg lg-stage transition-colors duration-500 overflow-x-hidden selection:bg-primary/20 selection:text-primary">
    <div class="lg-ambient" aria-hidden="true">
      <span class="lg-blob lg-blob-1" />
      <span class="lg-blob lg-blob-2" />
      <span class="lg-blob lg-blob-3" />
    </div>
    <div class="absolute top-6 right-6 z-20">
      <ThemeToggle variant="card" />
    </div>
    <main class="flex-1 flex flex-col items-center justify-center p-4 sm:p-6 z-10 w-full h-full">
      <slot />
    </main>
  </div>
</template>
