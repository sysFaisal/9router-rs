<!-- ponytail: port 1:1 dari 9router cli-tools/components/ToolSummaryCard.js. Status berasal dari props (asal: payload /api/cli-tools/all-statuses) — di slice statis diteruskan apa adanya dari CLIToolsPageClient. -->
<script setup>
import { computed } from "vue";
import Card from "@/shared/components/Card.vue";

// Derive simple connected/configured/not-installed status from API payload
function getStatus(status, tool) {
  if (tool?.configType === "guide") return { label: "Guide", cls: "bg-blue-500/10 text-blue-600 dark:text-blue-400" };
  if (!status) return { label: "Unknown", cls: "bg-gray-500/10 text-gray-500" };
  if (!status.installed) return { label: "Not installed", cls: "bg-gray-500/10 text-gray-500" };
  if (status.has9Router) return { label: "Connected", cls: "bg-green-500/10 text-green-600 dark:text-green-400" };
  return { label: "Not configured", cls: "bg-yellow-500/10 text-yellow-600 dark:text-yellow-400" };
}

const props = defineProps({
  toolId: { type: String, default: "" },
  tool: { type: Object, default: () => ({}) },
  status: { type: Object, default: null },
});

const s = computed(() => getStatus(props.status, props.tool));
</script>

<template>
  <router-link :to="`/dashboard/cli-tools/${toolId}`" class="block">
    <Card padding="sm" class="h-full overflow-hidden hover:border-brand-500/50 transition-colors cursor-pointer">
      <div class="flex h-full flex-col gap-2">
        <div class="flex items-center gap-3">
          <div class="size-8 flex items-center justify-center shrink-0">
            <img
              v-if="tool.image"
              :src="tool.image"
              :alt="tool.name"
              width="32"
              height="32"
              class="size-8 object-contain rounded-lg"
              loading="lazy"
              decoding="async"
              @error="(e) => { e.target.style.display = 'none'; }"
            />
            <span v-else-if="tool.icon" class="material-symbols-outlined text-[28px]" :style="{ color: tool.color }">{{ tool.icon }}</span>
          </div>
          <div class="min-w-0 flex-1">
            <h3 class="font-medium text-sm truncate">{{ tool.name }}</h3>
            <span :class="`inline-block mt-1 px-1.5 py-0.5 text-[10px] font-medium rounded-full ${s.cls}`">{{ s.label }}</span>
          </div>
          <span class="material-symbols-outlined text-text-muted text-[18px] shrink-0">chevron_right</span>
        </div>
      </div>
    </Card>
  </router-link>
</template>
