<!-- ponytail: port 1:1 dari 9router providers/components/MinimaxLeaseButton.js. Lease-connect asal memanggil API broker desktop -> lokal no-op visual (tidak ada fetch, tidak ada koneksi palsu); tombol tetap bisa diklik tapi tidak berubah state. -->
<script setup>
const props = defineProps({
  providerId: { type: String, required: true },
  onConnected: { type: Function, default: undefined },
  size: { type: String, default: "sm" },
});
void props;
</script>

<template>
  <!-- ponytail: Connect asal memanggil API lease; belum ada endpoint -> no-op lokal, tanpa toast sukses. -->
  <button
    type="button"
    :class="`lg-btn inline-flex items-center justify-center gap-2 font-semibold cursor-pointer whitespace-nowrap transition-all duration-150 ease-out active:scale-[0.97] h-7 px-3 text-xs rounded-full bg-white/50 hover:bg-white/65 dark:bg-white/10 dark:hover:bg-white/14 border border-border text-text-main`"
    title="Borrow the signed-in MiniMax Code desktop app's login — no second sign-in, refresh stays with the desktop app"
  >
    <span aria-hidden="true" class="material-symbols-outlined text-[18px]">desktop_windows</span>
    Use Desktop App
  </button>
</template>
