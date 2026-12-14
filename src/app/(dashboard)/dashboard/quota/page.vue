<!-- ponytail: port 1:1 dari 9router quota/page.js (Suspense fallback CardSkeleton membungkus ProviderLimits). -->
<script setup>
import { Suspense } from "vue";
import Loading from "@/shared/components/Loading.vue";
import ProviderLimits from "../usage/components/ProviderLimits/index.vue";
</script>

<template>
  <Suspense>
    <ProviderLimits />
    <template #fallback>
      <Loading type="card" />
    </template>
  </Suspense>
</template>
