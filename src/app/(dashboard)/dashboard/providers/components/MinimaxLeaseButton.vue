<!-- ponytail: port 1:1 dari 9router providers/components/MinimaxLeaseButton.js. Click POST /api/oauth/{providerId}/lease-connect; onConnected() hanya setelah ok. -->
<script setup>
import { ref } from "vue";
import Button from "@/shared/components/Button.vue";
import { translate } from "@/i18n/runtime.js";

const props = defineProps({
  providerId: { type: String, required: true },
  onConnected: { type: Function, default: undefined },
  size: { type: String, default: "sm" },
});

const busy = ref(false);
const error = ref("");
const busyTitle = translate("Borrow the signed-in MiniMax Code desktop app's login — no second sign-in, refresh stays with the desktop app");

async function handleConnect() {
  busy.value = true;
  error.value = "";
  try {
    const res = await fetch(`/api/oauth/${props.providerId}/lease-connect`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({}),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      error.value = data.error || "Could not reach the MiniMax Code desktop app";
      return;
    }
    if (typeof props.onConnected === "function") props.onConnected();
  } catch (err) {
    error.value = err?.message || "Could not reach the MiniMax Code desktop app";
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <span class="inline-flex flex-col">
    <Button
      :size="size"
      icon="desktop_windows"
      variant="secondary"
      :disabled="busy"
      :title="busyTitle"
      @click="handleConnect"
    >
      {{ busy ? translate("Connecting...") : translate("Use Desktop App") }}
    </Button>
    <p v-if="error" class="w-full text-xs text-red-500 break-words">{{ error }}</p>
  </span>
</template>
