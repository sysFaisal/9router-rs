<!-- ponytail: port 1:1 dari 9router cli-tools/components/MitmLinkCard.js. -->
<script setup>
import Card from "@/shared/components/Card.vue";

const props = defineProps({
  tool: { type: Object, default: () => ({}) },
});
</script>

<template>
  <router-link to="/dashboard/mitm" class="block">
    <Card padding="sm" class="overflow-hidden hover:border-brand-500/50 transition-colors cursor-pointer">
      <div class="flex items-center justify-between">
        <div class="flex items-center gap-3">
          <div class="size-8 flex items-center justify-center shrink-0">
            <img
              :src="props.tool.image"
              :alt="props.tool.name"
              width="32"
              height="32"
              class="size-8 object-contain rounded-lg"
              loading="lazy"
              decoding="async"
              @error="(e) => { e.target.style.display = 'none'; }"
            />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <h3 class="font-medium text-sm">{{ props.tool.name }}</h3>
              <span class="px-1.5 py-0.5 text-[10px] font-medium bg-purple-500/10 text-purple-600 dark:text-purple-400 rounded-full">MITM</span>
            </div>
            <p class="text-xs text-text-muted truncate">{{ props.tool.description }}</p>
          </div>
        </div>
        <span class="material-symbols-outlined text-text-muted text-[20px]">chevron_right</span>
      </div>
    </Card>
  </router-link>
</template>
