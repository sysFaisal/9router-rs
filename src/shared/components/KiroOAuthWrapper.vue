<!-- ponytail: port 1:1 dari 9router src/shared/components/KiroOAuthWrapper.js dalam pola Vue setara; wrapper hanya meneruskan state pilihan method ke KiroAuthModal/OAuthModal/KiroSocialOAuthModal dan tidak menjalankan flow OAuth asal apa pun (flow anak sudah non-operasional di slice statis). -->
<script setup>
import { ref } from "vue";
import OAuthModal from "@/shared/components/OAuthModal.vue";
import KiroAuthModal from "@/shared/components/KiroAuthModal.vue";
import KiroSocialOAuthModal from "@/shared/components/KiroSocialOAuthModal.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const authMethod = ref(null); // null | "builder-id" | "idc" | "social" | "import"
const socialProvider = ref(null); // "google" | "github"
const idcConfig = ref(null);

function handleMethodSelect(method, config) {
  if (method === "builder-id") {
    // Use device code flow (AWS Builder ID)
    authMethod.value = "builder-id";
  } else if (method === "idc") {
    // Use device code flow with IDC config
    authMethod.value = "idc";
    idcConfig.value = config;
  } else if (method === "social") {
    // Use social login with manual callback
    authMethod.value = "social";
    socialProvider.value = config.provider;
  } else if (method === "import" || method === "api-key") {
    // Import / API-key handled in KiroAuthModal, just close
    props.onSuccess?.();
    emit("success");
  }
}

function handleBack() {
  authMethod.value = null;
  socialProvider.value = null;
  idcConfig.value = null;
}

function handleSocialSuccess() {
  authMethod.value = null;
  socialProvider.value = null;
  props.onSuccess?.();
  emit("success");
  props.onClose?.(); // Close modal after success
  emit("update:isOpen", false);
  emit("close");
}

function handleDeviceSuccess() {
  authMethod.value = null;
  idcConfig.value = null;
  props.onSuccess?.();
  emit("success");
  props.onClose?.(); // Close modal after success
  emit("update:isOpen", false);
  emit("close");
}

function handleClose() {
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}
</script>

<template>
  <!-- Show method selection first -->
  <KiroAuthModal
    v-if="!authMethod"
    :is-open="isOpen"
    :on-method-select="handleMethodSelect"
    :on-close="handleClose"
    @method-select="handleMethodSelect"
  />

  <!-- Show device code flow (Builder ID or IDC) -->
  <OAuthModal
    v-else-if="authMethod === 'builder-id' || authMethod === 'idc'"
    :is-open="isOpen"
    provider="kiro"
    :provider-info="providerInfo"
    :on-success="handleDeviceSuccess"
    :on-close="handleBack"
    :idc-config="idcConfig"
  />

  <!-- Show social login flow (Google/GitHub with manual callback) -->
  <KiroSocialOAuthModal
    v-else-if="authMethod === 'social' && socialProvider"
    :is-open="isOpen"
    :provider="socialProvider"
    :on-success="handleSocialSuccess"
    :on-close="handleBack"
  />
</template>
