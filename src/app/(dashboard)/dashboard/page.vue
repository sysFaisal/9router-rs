<!-- ponytail: port 1:1 dari 9router dashboard/page.js (7 baris) yang me-render EndpointPageClient; tidak ada route backend machine-id, jadi tanpa prop machineId. -->
<template>
  <EndpointPageClient />
</template>

<script setup>
import EndpointPageClient from "./endpoint/EndpointPageClient.vue";
</script>
