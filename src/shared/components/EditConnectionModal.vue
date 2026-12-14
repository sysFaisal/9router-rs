<!-- ponytail: port 1:1 dari 9router src/shared/components/EditConnectionModal.js. Save/validate/test/reconnect asal memanggil API/OAuth — di slice statis dibuat disabled/no-op (lihat handler di script), tanpa mengirim atau menyimpan kredensial; Cancel/close tetap lokal. Prop proxyPools dipertahankan setara API asal (asal tidak merender UI proxy di modal ini). Helper azureDeployment.js asal disalin lokal karena modul itu belum terport di repo target. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Input from "@/shared/components/Input.vue";
import Button from "@/shared/components/Button.vue";
import Badge from "@/shared/components/Badge.vue";
import Select from "@/shared/components/Select.vue";
import AzureDeploymentPoolFields from "@/shared/components/AzureDeploymentPoolFields.vue";
import { isOpenAICompatibleProvider, isAnthropicCompatibleProvider, AI_PROVIDERS } from "@/shared/constants/providers.js";

// ponytail: helper murni asal open-sse/providers/azureDeployment.js disalin lokal karena modul itu belum terport di repo target; ganti dengan import dari modul tersebut saat terport.
function parseAzureDeploymentNames(names) {
  return [...new Set((names || "").split(",").map((name) => name.trim()).filter(Boolean))];
}
function getAzureDeploymentPool(data) {
  return data?.deploymentMode === "pool" && Array.isArray(data.enabledModels)
    ? data.enabledModels.filter((name) => typeof name === "string" && name.trim()).map((name) => name.trim())
    : [];
}

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  connection: { type: Object, default: null },
  proxyPools: { type: Array, default: () => [] },
  onSave: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
  onReconnect: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "update:isOpen"]);

const formData = ref({
  name: "",
  priority: 1,
  apiKey: "",
});
const azureData = ref({
  azureEndpoint: "",
  apiVersion: "2024-10-01-preview",
  deployment: "",
  deploymentMode: "fixed",
  deploymentNames: "",
  organization: "",
});
const cloudflareData = ref({ accountId: "" });
const awsData = ref({ profile: "", region: "", accessKeyId: "", sessionToken: "" });
const clearAwsSessionToken = ref(false);
const region = ref("");
const testing = ref(false);
const testResult = ref(null);
const validating = ref(false);
const validationResult = ref(null);
const saving = ref(false);

// Asal: useEffect [connection, isOpen] mengisi ulang form dari connection.
watch(
  [() => props.connection, () => props.isOpen],
  () => {
    const connection = props.connection;
    if (!connection) return;
    formData.value = {
      name: connection.name || "",
      priority: connection.priority || 1,
      apiKey: "",
    };
    // Load Azure-specific data if present
    if (connection.provider === "azure" && connection.providerSpecificData) {
      azureData.value = {
        azureEndpoint: connection.providerSpecificData.azureEndpoint || "",
        apiVersion: connection.providerSpecificData.apiVersion || "2024-10-01-preview",
        deployment: connection.providerSpecificData.deployment || "",
        deploymentMode: connection.providerSpecificData.deploymentMode === "pool" ? "pool" : "fixed",
        deploymentNames: getAzureDeploymentPool(connection.providerSpecificData).join(", "),
        organization: connection.providerSpecificData.organization || "",
      };
    }
    if (connection.provider === "cloudflare-ai" && connection.providerSpecificData) {
      cloudflareData.value = { accountId: connection.providerSpecificData.accountId || "" };
    }
    if (AI_PROVIDERS?.[connection.provider]?.credentialForm === "aws") {
      const psd = connection.providerSpecificData || {};
      awsData.value = {
        profile: psd.profile || "",
        region: psd.region || "",
        accessKeyId: psd.accessKeyId || "",
        sessionToken: "",
      };
      clearAwsSessionToken.value = false;
    }
    // Load region for providers that support it (e.g. xiaomi-tokenplan)
    const providerCfg = AI_PROVIDERS?.[connection.provider];
    if (providerCfg?.regions) {
      const savedRegion = connection.providerSpecificData?.region || providerCfg.defaultRegion || providerCfg.regions[0]?.id || "";
      region.value = savedRegion;
    }
    testResult.value = null;
    validationResult.value = null;
  },
  { immediate: true },
);

const isOAuth = computed(() => props.connection?.authType === "oauth");
const isAzure = computed(() => props.connection?.provider === "azure");
const isCloudflareAi = computed(() => props.connection?.provider === "cloudflare-ai");
const usesAwsCredentialForm = computed(() => AI_PROVIDERS?.[props.connection?.provider]?.credentialForm === "aws");
const isCompatible = computed(() =>
  props.connection
    ? isOpenAICompatibleProvider(props.connection.provider) || isAnthropicCompatibleProvider(props.connection.provider)
    : false,
);
const providerRegions = computed(() => (props.connection ? AI_PROVIDERS?.[props.connection.provider]?.regions || null : null));
const regionOptions = computed(() => (providerRegions.value || []).map((r) => ({ value: r.id, label: r.label })));
const azurePool = computed(() => parseAzureDeploymentNames(azureData.value.deploymentNames));

function onPriorityChange(value) {
  formData.value = { ...formData.value, priority: Number.parseInt(value, 10) || 1 };
}
function onAzureChange(next) {
  azureData.value = next;
}
function onRegionChange(value) {
  region.value = value;
}
function onClearAwsSessionTokenChange() {
  if (clearAwsSessionToken.value) {
    awsData.value = { ...awsData.value, sessionToken: "" };
  }
}
function handleClose() {
  if (typeof props.onClose === "function") props.onClose();
  emit("update:isOpen", false);
  emit("close");
}

// ponytail: handleTest asal memanggil endpoint test koneksi — dibuat no-op di slice statis; tombol Test Connection disabled, tanpa sukses palsu.
function handleTest() {}

// ponytail: handleValidate asal mengirim API key ke endpoint validate — dibuat no-op di slice statis; tombol Check disabled, kredensial tidak dikirim dan tidak disimpan.
function handleValidate() {}

// ponytail: handleSubmit asal memvalidasi lalu menyimpan perubahan koneksi termasuk kredensial — dibuat no-op di slice statis; tombol Save disabled, tidak ada yang disimpan.
function handleSubmit() {}
</script>

<template>
  <Modal v-if="connection" :is-open="isOpen" title="Edit Connection" @close="handleClose">
    <div class="flex flex-col gap-4">
      <Input
        v-model="formData.name"
        label="Name"
        :placeholder="isOAuth ? 'Account name' : 'Production Key'"
      />
      <div v-if="isOAuth && connection.email" class="bg-sidebar/50 p-3 rounded-lg">
        <p class="text-sm text-text-muted mb-1">Email</p>
        <p class="font-medium">{{ connection.email }}</p>
      </div>
      <Input
        :model-value="formData.priority"
        label="Priority"
        type="number"
        @update:model-value="onPriorityChange"
      />

      <template v-if="!isOAuth">
        <div class="flex gap-2">
          <Input
            v-model="formData.apiKey"
            label="API Key"
            type="password"
            placeholder="Enter new API key"
            hint="Leave blank to keep the current API key."
            class-name="flex-1"
          />
          <div class="pt-6">
            <!-- ponytail: Check asal memvalidasi API key ke API — dibuat disabled/no-op di slice statis; kredensial tidak dikirim. -->
            <Button variant="secondary" disabled @click="handleValidate">
              {{ validating ? "Checking..." : "Check" }}
            </Button>
          </div>
        </div>
        <Badge v-if="validationResult" :variant="validationResult === 'success' ? 'success' : 'error'">
          {{ validationResult === "success" ? "Valid" : "Invalid" }}
        </Badge>
      </template>

      <div v-if="isAzure" class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
        <h3 class="font-semibold mb-3 text-sm">Azure OpenAI Configuration</h3>
        <div class="flex flex-col gap-3">
          <Input
            v-model="azureData.azureEndpoint"
            label="Azure Endpoint"
            placeholder="https://your-resource.openai.azure.com"
            hint="Your Azure OpenAI resource endpoint URL"
          />
          <Input
            v-model="azureData.deployment"
            label="Deployment Name"
            placeholder="gpt-4"
            hint="The deployment name in your Azure resource"
          />
          <Input
            v-model="azureData.apiVersion"
            label="API Version"
            placeholder="2024-10-01-preview"
            hint="Azure OpenAI API version to use"
          />
          <AzureDeploymentPoolFields
            :data="azureData"
            @change="onAzureChange"
          />
          <Input
            v-model="azureData.organization"
            label="Organization"
            placeholder="Organization ID"
            hint="Required for billing"
          />
        </div>
      </div>

      <div v-if="usesAwsCredentialForm" class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
        <h3 class="font-semibold mb-3 text-sm">AWS Bedrock Credentials</h3>
        <div class="flex flex-col gap-3">
          <Input
            v-model="awsData.profile"
            label="AWS Profile (SSO — recommended)"
            placeholder="my-sso-profile"
            hint="Clear this to use static keys instead; a profile takes precedence."
          />
          <Input
            v-model="awsData.region"
            label="Region"
            placeholder="us-east-1"
          />
          <Input
            v-model="awsData.accessKeyId"
            label="Access Key ID (only for static keys)"
            placeholder="AKIA..."
          />
          <Input
            v-model="awsData.sessionToken"
            label="Session Token (only for temporary ASIA… keys)"
            type="password"
            placeholder="FwoGZXIvYXdz..."
            hint="Leave blank to keep the saved token. Enter a new token to replace it."
            :disabled="clearAwsSessionToken"
          />
          <label class="flex items-center gap-2 text-sm text-text-muted">
            <input
              v-model="clearAwsSessionToken"
              type="checkbox"
              @change="onClearAwsSessionTokenChange"
            />
            Remove saved session token
          </label>
        </div>
      </div>

      <Select
        v-if="providerRegions"
        :model-value="region"
        label="Region"
        :options="regionOptions"
        @update:model-value="onRegionChange"
      />

      <div v-if="!isCompatible && !isAzure && !isCloudflareAi" class="flex items-center gap-3">
        <!-- ponytail: Test Connection asal memanggil endpoint test — dibuat disabled/no-op di slice statis; tanpa hasil sukses palsu. -->
        <Button variant="secondary" disabled @click="handleTest">
          {{ testing ? "Testing..." : "Test Connection" }}
        </Button>
        <!-- ponytail: Reconnect asal menjalankan ulang login OAuth provider — dibuat disabled/no-op di slice statis. -->
        <Button v-if="isOAuth && onReconnect" variant="secondary" icon="sync" disabled>
          Reconnect
        </Button>
        <Badge v-if="testResult" :variant="testResult === 'success' ? 'success' : 'error'">
          {{ testResult === "success" ? "Valid" : "Failed" }}
        </Badge>
      </div>

      <div class="flex gap-2">
        <!-- ponytail: Save asal menyimpan perubahan koneksi termasuk kredensial via callback pemakai/API — dibuat disabled/no-op di slice statis; tidak ada yang disimpan. -->
        <Button full-width disabled @click="handleSubmit">
          {{ saving ? "Saving..." : "Save" }}
        </Button>
        <Button variant="ghost" full-width @click="handleClose">Cancel</Button>
      </div>
    </div>
  </Modal>
</template>
