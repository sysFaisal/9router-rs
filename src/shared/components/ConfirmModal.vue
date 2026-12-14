<!-- ponytail: port ConfirmModal dari 9router src/shared/components/Modal.js -->
<script setup>
import Modal from "./Modal.vue";
import Button from "./Button.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  title: { type: String, default: "Confirm" },
  message: { type: String, default: undefined },
  confirmText: { type: String, default: "Confirm" },
  cancelText: { type: String, default: "Cancel" },
  variant: { type: String, default: "danger" },
  loading: { type: Boolean, default: false },
});

const emit = defineEmits(["close", "confirm", "update:isOpen"]);
function onClose() {
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <Modal :is-open="isOpen" :title="title" size="sm" @close="onClose">
    <p class="text-text-muted">{{ props.message }}</p>
    <template #footer>
      <Button variant="ghost" :disabled="props.loading" @click="onClose">{{ cancelText }}</Button>
      <Button :variant="props.variant" :loading="props.loading" @click="emit('confirm')">{{ props.confirmText }}</Button>
    </template>
  </Modal>
</template>
