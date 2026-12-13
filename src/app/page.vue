<!-- ponytail: port dari 9router src/app/page.js (redirect('/dashboard') -> route / di router/index.js yang langsung ke landing; halaman ini tidak dipakai router, dipertahankan 1:1 sebagai guard). -->
<script setup>
import { onMounted } from "vue";
import { useRouter } from "vue-router";

const router = useRouter();
onMounted(() => router.replace("/dashboard"));
</script>

<template>
  <div />
</template>
