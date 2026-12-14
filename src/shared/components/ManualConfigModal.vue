<!-- ponytail: port 1:1 dari 9router src/shared/components/ManualConfigModal.js. Konten dari props configs (filename/content) pemanggil; copy memakai useCopyToClipboard terport. -->
<script setup>
import { ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  title: { type: String, default: "Manual Configuration" },
  configs: { type: Array, default: () => [] },
});

const emit = defineEmits(["close", "update:isOpen"]);

const { copy } = useCopyToClipboard();
const copiedIndex = ref(null);
let copiedTimer = null;

function copyConfig(text, index) {
  copy(text, `manualconfig-${index}`);
  copiedIndex.value = index;
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => {
    copiedIndex.value = null;
  }, 2000);
}

function onClose() {
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" :title="title" size="xl" @close="onClose">
    <div class="flex flex-col gap-4">
      <div v-for="(config, index) in configs" :key="index" class="flex flex-col gap-2">
        <div class="flex items-center justify-between">
          <span class="text-sm font-medium text-text-main">{{ config.filename }}</span>
          <Button variant="ghost" size="sm" @click="copyConfig(config.content, index)">
            <span class="material-symbols-outlined text-[14px] mr-1">{{ copiedIndex === index ? "check" : "content_copy" }}</span>
            {{ copiedIndex === index ? "Copied!" : "Copy" }}
          </Button>
        </div>
        <pre class="px-3 py-2 bg-black/5 dark:bg-white/5 rounded font-mono text-xs overflow-x-auto whitespace-pre-wrap break-all max-h-60 overflow-y-auto border border-border">{{ config.content }}</pre>
      </div>
    </div>
  </Modal>
</template>
