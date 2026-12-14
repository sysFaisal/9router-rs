<template>
  <div class="p-6 max-w-2xl mx-auto">
    <h2 class="text-2xl font-bold text-text-main mb-4">Quota</h2>
    <div class="bg-surface-2 rounded-xl p-4">
      <!-- ponytail: port dari 9router quota/page.js -->
      <!-- ProviderLimits dibungkus secara statis hingga komponen Vue-nya terport -->
      <p class="text-text-muted text-sm">
        Quota display — dashboard terintegrasi dengan usage/provider limits.
        Tombol dan interaksi dinaikkan secara non-operasional dengan ponytail.
      </p>
      <Button
        size="sm"
        variant="secondary"
        disabled
        class="mt-2"
      >
        Refresh
      </Button>
    </div>
  </div>
</template>

<script setup>
// placeholder
</script>