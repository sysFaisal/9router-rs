<!-- ponytail: port 1:1 dari 9router endpoint/page.js. getMachineId server asal diganti prop preview kosong (halaman statis). -->
<template>
  <EndpointPageClient machine-id="preview-machine" />
</template>

<script setup>
import EndpointPageClient from "./EndpointPageClient.vue";
</script>
