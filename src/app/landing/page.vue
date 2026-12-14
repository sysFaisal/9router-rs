<!-- ponytail: port 1:1 dari 9router src/app/landing/page.js -->
<script setup>
import { useRouter } from "vue-router";
import Navigation from "./components/Navigation.vue";
import HeroSection from "./components/HeroSection.vue";
import FlowAnimation from "./components/FlowAnimation.vue";
import HowItWorks from "./components/HowItWorks.vue";
import Features from "./components/Features.vue";
import GetStarted from "./components/GetStarted.vue";
import Footer from "./components/Footer.vue";

const router = useRouter();
</script>

<template>
  <div class="relative text-white font-sans overflow-x-hidden antialiased selection:bg-[#e56a4a] selection:text-white">
    <!-- Animated Background -->
    <div class="fixed inset-0 z-0 overflow-hidden pointer-events-none bg-[#1a1a1a]">
      <!-- Grid pattern -->
      <div
        class="absolute inset-0 opacity-[0.06]"
        :style="{
          backgroundImage: 'linear-gradient(to right, #e56a4a 1px, transparent 1px), linear-gradient(to bottom, #e56a4a 1px, transparent 1px)',
          backgroundSize: '50px 50px',
        }"
      />
      <!-- Animated gradient orbs -->
      <div class="absolute top-0 left-1/4 w-[700px] h-[700px] bg-[#e56a4a]/12 rounded-full blur-[130px] animate-blob" />
      <div class="absolute top-1/3 right-1/4 w-[600px] h-[600px] bg-purple-500/10 rounded-full blur-[130px] animate-blob" style="animation-delay: 2s; animation-duration: 22s" />
      <div class="absolute bottom-0 left-1/2 w-[650px] h-[650px] bg-blue-500/8 rounded-full blur-[130px] animate-blob" style="animation-delay: 4s; animation-duration: 25s" />
      <!-- Vignette effect -->
      <div class="absolute inset-0" :style="{ background: 'radial-gradient(circle at center, transparent 0%, rgba(24, 20, 17, 0.4) 100%)' }" />
    </div>

    <div class="relative z-10">
      <Navigation />

      <main>
        <!-- Hero with Flow Animation -->
        <div class="relative">
          <HeroSection />
          <div class="flex justify-center pb-20">
            <FlowAnimation />
          </div>
        </div>

        <GetStarted />
        <HowItWorks />
        <Features />

        <!-- CTA Section -->
        <section class="py-32 px-6 relative overflow-hidden">
          <div class="absolute inset-0 bg-linear-to-t from-[#e56a4a]/5 to-transparent pointer-events-none" />
          <div class="max-w-4xl mx-auto text-center relative z-10">
            <h2 class="text-4xl md:text-5xl font-semibold mb-6">Ready to Simplify Your AI Infrastructure?</h2>
            <p class="text-xl text-white/60 mb-10 max-w-2xl mx-auto">
              Join developers who are streamlining their AI integrations with 9Router. Open source and free to start.
            </p>
            <div class="flex flex-col sm:flex-row items-center justify-center gap-4">
              <button
                class="w-full sm:w-auto h-14 px-10 rounded-lg bg-[#e56a4a] hover:bg-[#c24a2f] text-white text-lg font-bold transition-all shadow-[var(--shadow-soft)]"
                @click="router.push('/dashboard')"
              >
                Start Free
              </button>
              <button
                class="w-full sm:w-auto h-14 px-10 rounded-lg border border-[#3a3a3a] hover:bg-[#262626] text-white text-lg font-bold transition-all"
                @click="window.open('https://github.com/decolua/9router#readme', '_blank')"
              >
                Read Documentation
              </button>
            </div>
          </div>
        </section>
      </main>

      <Footer />
    </div>
  </div>
</template>

<!-- Global styles for keyframes -->
<style>
@keyframes float {
  0%, 100% { transform: translateY(0); }
  50% { transform: translateY(-10px); }
}
@keyframes dash {
  to { stroke-dashoffset: -20; }
}
@keyframes blob {
  0%, 100% { transform: translate(0, 0) scale(1); }
  33% { transform: translate(30px, -50px) scale(1.1); }
  66% { transform: translate(-20px, 20px) scale(0.9); }
}
.animate-blob { animation: blob 20s ease-in-out infinite; }
</style>
