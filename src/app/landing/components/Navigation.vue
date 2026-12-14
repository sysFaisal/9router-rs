<!-- ponytail: port 1:1 dari 9router src/app/landing/components/Navigation.js -->
<script setup>
import { ref } from "vue";
import { useRouter } from "vue-router";

const mobileMenuOpen = ref(false);
const router = useRouter();
</script>

<template>
  <nav class="fixed top-0 z-50 w-full bg-[#1a1a1a]/80 backdrop-blur-md border-b border-[#3a3a3a]">
    <div class="max-w-7xl mx-auto px-6 h-16 flex items-center justify-between">
      <!-- Logo -->
      <button
        type="button"
        class="flex items-center gap-3 cursor-pointer bg-transparent border-none p-0"
        aria-label="Navigate to home"
        @click="router.push('/')"
      >
        <div class="size-8 rounded bg-linear-to-br from-brand-500 to-brand-700 flex items-center justify-center text-white">
          <span class="material-symbols-outlined text-[20px]">hub</span>
        </div>
        <h2 class="text-white text-xl font-bold tracking-tight">9Router</h2>
      </button>

      <!-- Desktop menu -->
      <div class="hidden md:flex items-center gap-8">
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#features">Features</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#how-it-works">How it Works</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router#readme" target="_blank" rel="noopener noreferrer">Docs</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors flex items-center gap-1" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">
          GitHub <span class="material-symbols-outlined text-[14px]">open_in_new</span>
        </a>
      </div>

      <!-- CTA + Mobile menu -->
      <div class="flex items-center gap-4">
        <button
          class="hidden sm:flex h-9 items-center justify-center rounded-lg px-4 bg-[#e56a4a] hover:bg-[#c24a2f] transition-all text-white text-sm font-bold shadow-[var(--shadow-soft)] hover:shadow-[var(--shadow-soft)]"
          @click="router.push('/dashboard')"
        >
          Get Started
        </button>
        <button
          type="button"
          class="md:hidden text-white p-2 -mr-2"
          :aria-label="mobileMenuOpen ? 'Close navigation' : 'Open navigation'"
          :aria-expanded="mobileMenuOpen"
          aria-controls="landing-mobile-menu"
          @click="mobileMenuOpen = !mobileMenuOpen"
        >
          <span class="material-symbols-outlined">{{ mobileMenuOpen ? "close" : "menu" }}</span>
        </button>
      </div>
    </div>

    <!-- Mobile menu dropdown -->
    <div v-if="mobileMenuOpen" id="landing-mobile-menu" class="md:hidden border-t border-[#3a3a3a] bg-[#1a1a1a]/95 backdrop-blur-md">
      <div class="flex flex-col gap-4 p-6">
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#features" @click="mobileMenuOpen = false">Features</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="#how-it-works" @click="mobileMenuOpen = false">How it Works</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router#readme" target="_blank" rel="noopener noreferrer">Docs</a>
        <a class="text-white/70 hover:text-white text-sm font-medium transition-colors" href="https://github.com/decolua/9router" target="_blank" rel="noopener noreferrer">GitHub</a>
        <button class="h-9 rounded-lg bg-[#e56a4a] hover:bg-[#c24a2f] text-white text-sm font-bold" @click="router.push('/dashboard')">
          Get Started
        </button>
      </div>
    </div>
  </nav>
</template>
