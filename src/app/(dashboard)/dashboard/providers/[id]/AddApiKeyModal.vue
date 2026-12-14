<!-- ponytail: port 1:1 dari 9router providers/[id]/AddApiKeyModal.js. Check/Save/Bulk nyata ke POST /api/providers/validate + onSave halaman (POST /api/providers) + auto-import commandcode; error server ditampilkan apa adanya. apiKey tidak pernah di-log. AzureDeploymentPoolFields shared masih stub -> dirender lokal setara di file ini. -->
<script setup>
import { computed, ref, watch } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  isOpen: { type: Boolean, required: true },
  provider: { type: String, default: undefined },
  providerName: { type: String, default: undefined },
  isCompatible: { type: Boolean, default: false },
  isAnthropic: { type: Boolean, default: false },
  authType: { type: String, default: undefined },
  authHint: { type: String, default: undefined },
  website: { type: String, default: undefined },
  proxyPools: { type: Array, default: () => [] },
  error: { type: String, default: undefined },
  existingNames: { type: Array, default: () => [] },
  onSave: { type: Function, required: true },
  onBulkDone: { type: Function, default: undefined },
  onClose: { type: Function, required: true },
});

const NONE_PROXY_POOL_VALUE = "__none__";
const BULK_PLACEHOLDER = `name1|sk-key1\nname2|sk-key2\nsk-key-only-auto-named`;
const isOllamaLocal = computed(() => props.provider === "ollama-local");
const isCookie = computed(() => props.authType === "cookie");
const isXaiApiKey = computed(() => props.provider === "xai" && !isCookie.value);
const credentialLabel = computed(() =>
  isCookie.value
    ? "Cookie Value"
    : props.provider === "qoder" || props.provider === "qoder-cn"
      ? "Personal Access Token (PAT)"
      : "API Key",
);
const credentialPlaceholder = computed(() =>
  isCookie.value
    ? props.provider === "grok-web"
      ? "sso=xxxxx... or just the raw value"
      : "eyJhbGciOi..."
    : isXaiApiKey.value
      ? "xai-..."
      : props.provider === "qoder" || props.provider === "qoder-cn"
        ? "pt-..."
        : "",
);
const isAzure = computed(() => props.provider === "azure");
const isCloudflareAi = computed(() => props.provider === "cloudflare-ai");
// ponytail: registry AI_PROVIDERS shared belum terport; provider spesifik disederhanakan lokal.
const usesAwsCredentialForm = computed(() => props.provider === "bedrock" || props.provider === "bedrock-xai");
const apiKeyOptionalWith = computed(() => (props.provider === "bedrock" || props.provider === "bedrock-xai" ? "profile" : null));
const bulkPlaceholder = computed(() =>
  isCloudflareAi.value
    ? `name1|sk-key1|acc123456\nname2|sk-key2|def789012\nsk-key-only-auto-named`
    : props.provider === "qoder" || props.provider === "qoder-cn"
      ? `name1|pt-xxxxx\nname2|pt-yyyyy\npt-only-auto-named`
      : BULK_PLACEHOLDER,
);

const formData = ref({
  name: "",
  apiKey: "",
  defaultModel: "",
  priority: 1,
  proxyPoolId: NONE_PROXY_POOL_VALUE,
  ollamaHostUrl: "",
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
const bedrockData = ref({ profile: "", region: "", accessKeyId: "", sessionToken: "" });
const validationResult = ref(null);
const validating = ref(false);
const saving = ref(false);
const cliDetecting = ref(false);
const cliDetectError = ref(null);
const mode = ref("single");
const bulkText = ref("");
const bulkResult = ref(null);

const azurePool = computed(() =>
  azureData.value.deploymentNames
    ? azureData.value.deploymentNames.split(",").map((s) => s.trim()).filter(Boolean)
    : [],
);

function nextConnectionName(base, names) {
  const label = base || "Connection";
  let n = 1;
  const taken = new Set(names || []);
  while (taken.has(`${label} ${n}`)) n++;
  return `${label} ${n}`;
}

const existingNamesKey = computed(() => (props.existingNames || []).join("\n"));
watch(
  () => props.isOpen,
  (open) => {
    if (!open) return;
    const names = existingNamesKey.value ? existingNamesKey.value.split("\n") : [];
    formData.value = { ...formData.value, name: nextConnectionName(props.providerName || props.provider, names) };
  },
);

const apiKeySatisfied = computed(() => {
  const psd = buildProviderSpecificData();
  if (apiKeyOptionalWith.value && psd?.[apiKeyOptionalWith.value]) return true;
  if (usesAwsCredentialForm.value) return !!formData.value.apiKey && !!psd?.accessKeyId;
  return !!formData.value.apiKey;
});

// ponytail: buildProviderSpecificData asal persis (tanpa region: registry AI_PROVIDERS belum terport).
function buildProviderSpecificData() {
  if (isOllamaLocal.value && formData.value.ollamaHostUrl.trim()) {
    return { baseUrl: formData.value.ollamaHostUrl.trim() };
  }
  if (isAzure.value) {
    return {
      azureEndpoint: azureData.value.azureEndpoint,
      apiVersion: azureData.value.apiVersion,
      deployment: azureData.value.deployment,
      deploymentMode: azureData.value.deploymentMode,
      ...(azureData.value.deploymentMode === "pool" ? { enabledModels: azurePool.value } : {}),
      organization: azureData.value.organization,
    };
  }
  if (isCloudflareAi.value) {
    return { accountId: cloudflareData.value.accountId };
  }
  if (usesAwsCredentialForm.value) {
    const data = {};
    if (bedrockData.value.profile.trim()) data.profile = bedrockData.value.profile.trim();
    if (bedrockData.value.region.trim()) data.region = bedrockData.value.region.trim();
    if (bedrockData.value.accessKeyId.trim()) data.accessKeyId = bedrockData.value.accessKeyId.trim();
    if (bedrockData.value.sessionToken.trim()) data.sessionToken = bedrockData.value.sessionToken.trim();
    return Object.keys(data).length ? data : undefined;
  }
  return undefined;
}

async function validateApiKey(apiKey, psd) {
  const res = await fetch("/api/providers/validate", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ provider: props.provider, apiKey, providerSpecificData: psd }),
  });
  const data = await res.json().catch(() => ({}));
  return !!data.valid;
}

async function handleValidate() {
  validating.value = true;
  try {
    const valid = await validateApiKey(formData.value.apiKey, buildProviderSpecificData());
    validationResult.value = valid ? "success" : "failed";
  } catch {
    validationResult.value = "failed";
  } finally {
    validating.value = false;
  }
}

async function handleSubmit() {
  if (!props.provider) return;
  if (!isOllamaLocal.value && !apiKeySatisfied.value) return;
  if (!isOllamaLocal.value) {
    if (!formData.value.name) return;
  }
  if (props.isCompatible && !formData.value.defaultModel.trim()) return;
  saving.value = true;
  try {
    let isValid = false;
    try {
      validating.value = true;
      validationResult.value = null;
      isValid = await validateApiKey(formData.value.apiKey, buildProviderSpecificData());
      validationResult.value = isValid ? "success" : "failed";
    } catch {
      validationResult.value = "failed";
    } finally {
      validating.value = false;
    }
    await props.onSave({
      name: formData.value.name || (isOllamaLocal.value ? "Ollama Local" : ""),
      apiKey: formData.value.apiKey,
      defaultModel: props.isCompatible ? formData.value.defaultModel.trim() : undefined,
      priority: formData.value.priority,
      proxyPoolId: formData.value.proxyPoolId === NONE_PROXY_POOL_VALUE ? null : formData.value.proxyPoolId,
      testStatus: isValid ? "active" : "unknown",
      providerSpecificData: buildProviderSpecificData(),
    });
  } finally {
    saving.value = false;
  }
}

// ponytail: planBulkAdd asal (bulkAdd.js) — parse baris + nama bebas-tabrakan terhadap existingNames.
function parseBulkLine(line) {
  const t = line.trim();
  if (!isCloudflareAi.value && /^LLM\|/i.test(t)) {
    return { baseName: "LLM", apiKey: t };
  }
  const parts = line.split("|");
  if (isCloudflareAi.value && parts.length >= 3) {
    return {
      baseName: parts[0].trim() || "Key",
      apiKey: parts.slice(1, -1).join("|").trim(),
      providerSpecificData: { accountId: parts[parts.length - 1].trim() },
    };
  }
  if (parts.length >= 2) {
    return { baseName: parts[0].trim() || "Key", apiKey: parts.slice(1).join("|").trim() };
  }
  return { baseName: "Key", apiKey: parts[0].trim() };
}

function planBulkAdd(text, existing) {
  const used = new Set((existing || []).map((n) => String(n).toLowerCase()));
  const plan = [];
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    const parsed = parseBulkLine(line);
    if (!parsed.apiKey) continue;
    let idx = 1;
    let name;
    do {
      name = `${parsed.baseName} ${idx}`;
      idx++;
    } while (used.has(name.toLowerCase()));
    used.add(name.toLowerCase());
    plan.push({ ...parsed, name });
  }
  return plan;
}

async function handleBulkSubmit() {
  const plan = planBulkAdd(bulkText.value, props.existingNames);
  if (!plan.length) return;
  saving.value = true;
  bulkResult.value = null;
  let success = 0;
  let failed = 0;
  for (const entry of plan) {
    let isValid = false;
    try {
      isValid = await validateApiKey(entry.apiKey, entry.providerSpecificData);
    } catch {
      isValid = false;
    }
    try {
      const res = await fetch("/api/providers", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          provider: props.provider,
          apiKey: entry.apiKey,
          name: entry.name,
          priority: 1,
          testStatus: isValid ? "active" : "unknown",
          ...(entry.providerSpecificData ? { providerSpecificData: entry.providerSpecificData } : {}),
        }),
      });
      if (res.ok) success++;
      else failed++;
    } catch {
      failed++;
    }
  }
  saving.value = false;
  bulkResult.value = { success, failed };
  if (success > 0 && props.onBulkDone) props.onBulkDone();
}

async function handleCommandCodeAutoImport() {
  cliDetecting.value = true;
  cliDetectError.value = null;
  try {
    const res = await fetch("/api/oauth/commandcode/auto-import", { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (data.found && data.apiKey) {
      formData.value = {
        ...formData.value,
        name: formData.value.name || data.userName || data.keyName || "CommandCode CLI",
        apiKey: data.apiKey,
      };
    } else {
      cliDetectError.value = data.error || "Could not find Command Code credentials";
    }
  } catch {
    cliDetectError.value = "Failed to auto-import from Command Code CLI";
  } finally {
    cliDetecting.value = false;
  }
}
function onAzureDeploymentModeChange(event) {
  azureData.value = { ...azureData.value, deploymentMode: event.target.value };
}
function onProxyPoolChange(event) {
  formData.value = { ...formData.value, proxyPoolId: event.target.value };
}
</script>

<template>
  <Modal v-if="provider" :is-open="isOpen" :title="`Add ${providerName || provider} ${credentialLabel}`" @close="onClose">
    <div class="flex flex-col gap-4">
      <div v-if="!usesAwsCredentialForm" class="flex gap-2">
        <Button size="sm" :variant="mode === 'single' ? 'primary' : 'ghost'" @click="mode = 'single'; bulkResult = null">Single</Button>
        <Button size="sm" :variant="mode === 'bulk' ? 'primary' : 'ghost'" @click="mode = 'bulk'; bulkResult = null">Bulk Add</Button>
      </div>

      <div v-if="mode === 'bulk'" class="flex flex-col gap-3">
        <p class="text-xs text-text-muted">
          <template v-if="isCloudflareAi">
            One key per line. Format: <code>name|apiKey|accountId</code> or just <code>apiKey</code> (auto-named by index).
          </template>
          <template v-else-if="provider === 'qoder' || provider === 'qoder-cn'">
            One PAT per line. Format: <code>name|pt-...</code> or just <code>pt-...</code> (auto-named by index).
          </template>
          <template v-else>
            One key per line. Format: <code>name|apiKey</code> or just <code>apiKey</code> (auto-named by index).
          </template>
        </p>
        <textarea
          :value="bulkText"
          :placeholder="bulkPlaceholder"
          class="w-full rounded border border-accent/30 bg-sidebar p-2 text-sm font-mono resize-y min-h-[140px] focus:outline-none focus:ring-1 focus:ring-primary"
          @input="bulkText = $event.target.value"
        />
        <div v-if="bulkResult" :class="`text-sm font-medium ${bulkResult.failed > 0 ? 'text-amber-600 dark:text-amber-400' : 'text-green-600 dark:text-green-400'}`">
          ✓ {{ bulkResult.success }} added<span v-if="bulkResult.failed > 0">, ✗ {{ bulkResult.failed }} failed</span>
        </div>
        <div class="flex gap-2">
          <Button full-width :loading="saving" :disabled="saving || !bulkText.trim()" @click="handleBulkSubmit">
            {{ saving ? "Adding..." : "Add All Keys" }}
          </Button>
          <Button variant="ghost" full-width @click="onClose">Cancel</Button>
        </div>
      </div>

      <div v-if="mode === 'single'" class="flex flex-col gap-4">
        <Input
          label="Name"
          :model-value="formData.name"
          :placeholder="isOllamaLocal ? 'Ollama Local' : 'Production Key'"
          @update:model-value="formData.name = $event"
        />
        <div v-if="isOllamaLocal" class="flex gap-2">
          <Input
            label="Ollama Host URL"
            :model-value="formData.ollamaHostUrl"
            placeholder="http://localhost:11434"
            class-name="flex-1"
            @update:model-value="formData.ollamaHostUrl = $event"
          />
          <div class="pt-7">
            <Button variant="secondary" :loading="validating" :disabled="validating || saving" @click="handleValidate">{{ validating ? "Checking..." : "Check" }}</Button>
          </div>
        </div>
        <div
          v-if="provider === 'commandcode'"
          class="flex items-center justify-between p-3 rounded bg-accent/10 border border-accent/20"
        >
          <div>
            <div class="text-xs font-medium text-text-main">Command Code CLI detected?</div>
            <div class="text-xs text-text-muted">Import API key directly from ~/.commandcode/auth.json</div>
          </div>
          <Button size="sm" variant="secondary" :loading="cliDetecting" :disabled="cliDetecting" @click="handleCommandCodeAutoImport">
            {{ cliDetecting ? "Importing..." : "Import from CLI" }}
          </Button>
          <p v-if="cliDetectError" class="text-xs text-red-700 dark:text-red-400 mt-1">{{ cliDetectError }}</p>
        </div>
        <div v-if="!isOllamaLocal" class="flex gap-2">
          <Input
            :label="credentialLabel"
            :type="isCookie ? 'text' : 'password'"
            :model-value="formData.apiKey"
            :placeholder="credentialPlaceholder"
            class-name="flex-1"
            @update:model-value="formData.apiKey = $event"
          />
          <div class="pt-7">
            <Button variant="secondary" :loading="validating" :disabled="validating || saving" @click="handleValidate">{{ validating ? "Checking..." : "Check" }}</Button>
          </div>
        </div>
        <p v-if="isXaiApiKey" class="text-xs text-text-muted">
          Use a direct xAI API key from console.x.ai. This is separate from Grok Build OAuth.
        </p>
        <p v-if="isCookie && authHint" class="text-xs text-text-muted">
          {{ authHint }}
          <template v-if="website">
            {{ " " }}
            <a :href="website" target="_blank" rel="noopener noreferrer" class="text-primary underline">Open {{ website.replace(/^https?:\/\//, "") }}</a>
          </template>
        </p>
        <Input
          v-if="isCompatible"
          label="Default Model"
          :model-value="formData.defaultModel"
          :placeholder="isAnthropic ? 'claude-3-5-sonnet-latest' : 'gpt-4o-mini'"
          @update:model-value="formData.defaultModel = $event"
        />
        <p v-if="isOllamaLocal" class="text-xs text-text-muted">
          Leave blank to use <code>http://localhost:11434</code>. For remote Ollama, enter the full host URL (e.g. <code>http://192.168.1.10:11434</code>).
        </p>
        <Badge v-if="validationResult" :variant="validationResult === 'success' ? 'success' : 'error'">
          {{ validationResult === "success" ? "Valid" : "Invalid" }}
        </Badge>
        <p v-if="error" class="text-xs text-red-500 break-words">{{ error }}</p>
        <p v-if="isCompatible" class="text-xs text-text-muted">
          Enter the model ID exactly as your compatible endpoint expects it. This model will be saved as the connection default.
        </p>

        <div v-if="isCloudflareAi" class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
          <h3 class="font-semibold mb-3 text-sm">Cloudflare Workers AI</h3>
          <Input
            label="Account ID"
            :model-value="cloudflareData.accountId"
            placeholder="abc123def456..."
            @update:model-value="cloudflareData.accountId = $event"
          />
          <p class="text-xs text-text-muted mt-2">
            Find your Account ID in the right sidebar of <a href="https://dash.cloudflare.com" target="_blank" rel="noopener noreferrer" class="text-primary underline">dash.cloudflare.com</a>
          </p>
        </div>

        <div v-if="usesAwsCredentialForm" class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
          <h3 class="font-semibold mb-3 text-sm">AWS Bedrock Credentials</h3>
          <div class="flex flex-col gap-3">
            <Input label="AWS Profile (SSO — recommended)" :model-value="bedrockData.profile" placeholder="my-sso-profile" @update:model-value="bedrockData.profile = $event" />
            <Input label="Region" :model-value="bedrockData.region" placeholder="us-east-1" @update:model-value="bedrockData.region = $event" />
          </div>
          <p class="text-xs text-text-muted mt-2">
            Set a profile from <code>~/.aws/config</code> and leave the API key empty, then run
            {{ " " }}<code>aws sso login --profile {{ bedrockData.profile || "my-sso-profile" }}</code>.
            Credentials refresh automatically.
          </p>
          <div class="flex flex-col gap-3 mt-4">
            <Input label="Access Key ID (only for static keys)" :model-value="bedrockData.accessKeyId" placeholder="AKIA..." @update:model-value="bedrockData.accessKeyId = $event" />
            <Input label="Session Token (only for temporary ASIA… keys)" type="password" :model-value="bedrockData.sessionToken" placeholder="FwoGZXIvYXdz..." @update:model-value="bedrockData.sessionToken = $event" />
          </div>
          <p class="text-xs text-text-muted mt-2">
            For static keys instead: put the AWS <strong>secret</strong> access key in the API Key
            field above and the access key id here. A profile, if set, takes precedence.
          </p>
        </div>

        <div v-if="isAzure" class="bg-sidebar/50 p-4 rounded-lg border border-accent/20">
          <h3 class="font-semibold mb-3 text-sm">Azure OpenAI Configuration</h3>
          <div class="flex flex-col gap-3">
            <Input label="Azure Endpoint" :model-value="azureData.azureEndpoint" placeholder="https://your-resource.openai.azure.com" @update:model-value="azureData.azureEndpoint = $event" />
            <Input label="Deployment Name" :model-value="azureData.deployment" placeholder="gpt-4" @update:model-value="azureData.deployment = $event" />
            <Input label="API Version" :model-value="azureData.apiVersion" placeholder="2024-10-01-preview" @update:model-value="azureData.apiVersion = $event" />
            <!-- ponytail: AzureDeploymentPoolFields shared masih stub — dirender lokal setara di file ini. -->
            <div class="flex flex-col gap-1.5">
              <label for="azure-deployment-routing" class="text-sm font-medium text-text-main">Deployment Routing</label>
              <select
                id="azure-deployment-routing"
                :value="azureData.deploymentMode"
                class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
                @change="onAzureDeploymentModeChange"
              >
                <option value="fixed">Single deployment</option>
                <option value="pool">Deployment pool</option>
              </select>
            </div>
            <Input
              v-if="azureData.deploymentMode === 'pool'"
              label="Deployment Names"
              :model-value="azureData.deploymentNames"
              hint="Enter the Azure deployment names separated by commas."
              @update:model-value="azureData.deploymentNames = $event"
            />
            <Input label="Organization" :model-value="azureData.organization" placeholder="Organization ID" @update:model-value="azureData.organization = $event" />
          </div>
        </div>

        <Input
          label="Priority"
          type="number"
          :model-value="formData.priority"
          @update:model-value="formData.priority = Number.parseInt($event) || 1"
        />

        <div class="flex flex-col gap-1.5">
          <label for="add-api-proxy-pool" class="text-sm font-medium text-text-main">Proxy Pool</label>
          <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
          <select
            id="add-api-proxy-pool"
            :value="formData.proxyPoolId"
            class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
            @change="onProxyPoolChange"
          >
            <option :value="NONE_PROXY_POOL_VALUE">None</option>
            <option v-for="pool in proxyPools || []" :key="pool.id" :value="pool.id">{{ pool.name }}</option>
          </select>
        </div>

        <p v-if="(proxyPools || []).length === 0" class="text-xs text-text-muted">
          No active proxy pools available. Create one in Proxy Pools page first.
        </p>

        <p class="text-xs text-text-muted">
          Legacy manual proxy fields are still accepted by API for backward compatibility.
        </p>

        <div class="flex gap-2">
          <Button full-width :loading="saving" :disabled="saving" @click="handleSubmit">
            Save
          </Button>
          <Button variant="ghost" full-width @click="onClose">Cancel</Button>
        </div>
      </div>
    </div>
  </Modal>
</template>
