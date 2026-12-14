<!-- ponytail: port 1:1 dari 9router src/shared/components/AzureDeploymentPoolFields.js. Pakai Select + Input shared Vue. Emit change membawa objek data baru sama seperti onChange asal. -->
<script setup>
import Input from "@/shared/components/Input.vue";
import Select from "@/shared/components/Select.vue";

const props = defineProps({
  data: { type: Object, required: true },
  onChange: { type: Function, default: undefined },
});

const emit = defineEmits(["change", "update:data"]);

function emitChange(next) {
  if (typeof props.onChange === "function") props.onChange(next);
  emit("change", next);
  emit("update:data", next);
}
function onDeploymentMode(value) {
  emitChange({ ...props.data, deploymentMode: value });
}
function onDeploymentNames(event) {
  emitChange({ ...props.data, deploymentNames: event.target.value });
}
</script>

<template>
  <Select
    label="Deployment Routing"
    :model-value="data.deploymentMode"
    :options="[
      { value: 'fixed', label: 'Single deployment' },
      { value: 'pool', label: 'Deployment pool' },
    ]"
    @change="onDeploymentMode"
  />
  <Input
    v-if="data.deploymentMode === 'pool'"
    label="Deployment Names"
    :model-value="data.deploymentNames"
    hint="Enter the Azure deployment names separated by commas."
    @input="onDeploymentNames"
  />
</template>
