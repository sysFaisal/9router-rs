<!-- ponytail: port 1:1 dari 9router src/shared/components/Pagination.js. Kontrol lokal murni: emit page-change / page-size-change (number); prop onPageChange/onPageSizeChange fungsi diterima sebagai fallback. Tanpa jaringan. -->
<script setup>
import { computed } from "vue";
import Button from "@/shared/components/Button.vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  currentPage: { type: Number, required: true },
  pageSize: { type: Number, required: true },
  totalItems: { type: Number, required: true },
  onPageChange: { type: Function, default: undefined },
  onPageSizeChange: { type: Function, default: undefined },
  className: { type: String, default: undefined },
});

const emit = defineEmits(["page-change", "page-size-change", "update:currentPage", "update:pageSize"]);
// ponytail: asal selector Rows hanya tampil bila onPageSizeChange ada; di Vue listener @page-size-change tidak terdeteksi andal via attrs — selector selalu tampil, emit tetap lokal murni. Sembunyikan via className bila tak perlu.

const totalPages = computed(() => Math.ceil(props.totalItems / props.pageSize));
const startItem = computed(() => (props.totalItems > 0 ? (props.currentPage - 1) * props.pageSize + 1 : 0));
const endItem = computed(() => Math.min(props.currentPage * props.pageSize, props.totalItems));

const pageNumbers = computed(() => {
  const pages = [];
  const showMax = 5;
  let start = Math.max(1, props.currentPage - 2);
  let end = Math.min(totalPages.value, start + showMax - 1);
  if (end - start + 1 < showMax) {
    start = Math.max(1, end - showMax + 1);
  }
  for (let i = start; i <= end; i++) pages.push(i);
  return pages;
});

function changePage(page) {
  if (typeof props.onPageChange === "function") props.onPageChange(page);
  emit("page-change", page);
  emit("update:currentPage", page);
}
function changePageSize(event) {
  const size = Number(event.target.value);
  if (typeof props.onPageSizeChange === "function") props.onPageSizeChange(size);
  emit("page-size-change", size);
  emit("update:pageSize", size);
}
</script>

<template>
  <div :class="cn('flex flex-col sm:flex-row items-center justify-between gap-4 py-4 px-2', className)">
    <div v-if="totalItems > 0" class="text-sm text-text-muted">
      Showing <span class="font-medium text-text-main">{{ startItem }}</span> to
      <span class="font-medium text-text-main">{{ endItem }}</span> of
      <span class="font-medium text-text-main">{{ totalItems }}</span> results
    </div>

    <div class="flex flex-wrap items-center justify-center gap-2 sm:gap-4">
      <div class="flex items-center gap-2">
        <span class="text-sm text-text-muted">Rows:</span>
        <select
          aria-label="Rows per page"
          :value="pageSize"
          class="h-9 px-3 rounded-full lg-inset text-sm text-text-main focus:outline-none focus:ring-2 focus:ring-primary/20 cursor-pointer"
          style="color-scheme: auto"
          @change="changePageSize"
        >
          <option v-for="size in [10, 20, 50]" :key="size" :value="size">{{ size }}</option>
        </select>
      </div>

      <div v-if="totalPages > 1" class="flex items-center gap-1">
        <Button
          variant="outline"
          size="sm"
          aria-label="Previous page"
          :disabled="currentPage === 1"
          class-name="w-9 px-0"
          @click="changePage(currentPage - 1)"
        >
          <span aria-hidden="true" class="material-symbols-outlined text-[18px]">chevron_left</span>
        </Button>

        <template v-if="pageNumbers[0] > 1">
          <Button variant="ghost" size="sm" class-name="w-9 px-0 hidden sm:inline-flex" @click="changePage(1)">1</Button>
          <span v-if="pageNumbers[0] > 2" class="text-text-muted px-1 hidden sm:inline">...</span>
        </template>

        <Button
          v-for="page in pageNumbers"
          :key="page"
          :variant="currentPage === page ? 'primary' : 'ghost'"
          size="sm"
          :aria-current="currentPage === page ? 'page' : undefined"
          :class-name="cn('w-9 px-0', currentPage === page ? 'inline-flex' : 'hidden sm:inline-flex')"
          @click="changePage(page)"
        >
          {{ page }}
        </Button>

        <template v-if="pageNumbers[pageNumbers.length - 1] < totalPages">
          <span v-if="pageNumbers[pageNumbers.length - 1] < totalPages - 1" class="text-text-muted px-1 hidden sm:inline">...</span>
          <Button variant="ghost" size="sm" class-name="w-9 px-0 hidden sm:inline-flex" @click="changePage(totalPages)">
            {{ totalPages }}
          </Button>
        </template>

        <Button
          variant="outline"
          size="sm"
          aria-label="Next page"
          :disabled="currentPage === totalPages"
          class-name="w-9 px-0"
          @click="changePage(currentPage + 1)"
        >
          <span aria-hidden="true" class="material-symbols-outlined text-[18px]">chevron_right</span>
        </Button>
      </div>
    </div>
  </div>
</template>
