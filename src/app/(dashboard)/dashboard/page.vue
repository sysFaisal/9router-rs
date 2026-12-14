<!-- ponytail: port 1:1 dari 9router dashboard/page.js (7 baris) yang me-render EndpointPageClient dengan machineId server. getMachineId diganti string preview lokal; EndpointPageClient.vue sudah terport di folder endpoint/ (worker lain) dan dipakai apa adanya. -->
<template>
  <!-- ponytail: static preview machine id; ganti dengan getMachineId asal saat endpoint area ini terport. -->
  <EndpointPageClient machine-id="preview-machine" />
</template>

<script setup>
import EndpointPageClient from "./endpoint/EndpointPageClient.vue";
</script>
