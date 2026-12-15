<!-- ponytail: port 1:1 dari 9router src/shared/components/KiroAuthModal.js — auto-detect GET /api/oauth/kiro/auto-import, POST import|import-cli-proxy|api-key. Tokens/API keys only sent to backend endpoints, never logged. Social buttons route via onMethodSelect("social") to parent (KiroOAuthWrapper → KiroSocialOAuthModal). -->
<script setup>
import { ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  onMethodSelect: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "update:isOpen", "method-select"]);

const selectedMethod = ref(null);
const idcStartUrl = ref("");
const idcRegion = ref("us-east-1");
const refreshToken = ref("");
const cliProxyJson = ref("");
const apiKey = ref("");
const apiKeyRegion = ref("us-east-1");
const error = ref(null);
const importing = ref(false);
const autoDetecting = ref(false);
const autoDetected = ref(false);
const idcCredentials = ref(null);

// Auto-detect token when import method is selected
watch(
  [selectedMethod, () => props.isOpen],
  async ([method, open]) => {
    if (method !== "import" || !open) return;
    autoDetecting.value = true;
    error.value = null;
    autoDetected.value = false;
    idcCredentials.value = null;
    try {
      const res = await fetch("/api/oauth/kiro/auto-import", { credentials: "same-origin" });
      const data = await res.json().catch(() => ({}));
      if (selectedMethod.value !== "import" || !props.isOpen) return;
      if (data.found) {
        refreshToken.value = data.refreshToken;
        autoDetected.value = true;
        if (data.clientId && data.clientSecret) {
          idcCredentials.value = {
            clientId: data.clientId,
            clientSecret: data.clientSecret,
            region: data.region,
            authMethod: data.authMethod,
            profileArn: data.profileArn,
          };
        }
      } else {
        error.value = data.error || "Could not auto-detect token";
      }
    } catch {
      if (selectedMethod.value === "import" && props.isOpen) error.value = "Failed to auto-detect token";
    } finally {
      autoDetecting.value = false;
    }
  },
);

function handleClose() {
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

function handleMethodSelect(method) {
  selectedMethod.value = method;
  error.value = null;
}

function handleBack() {
  selectedMethod.value = null;
  error.value = null;
}

async function handleImportToken() {
  if (!refreshToken.value.trim()) {
    error.value = "Please enter a refresh token";
    return;
  }
  importing.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/kiro/import", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        refreshToken: refreshToken.value.trim(),
        ...(idcCredentials.value || {}),
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.error || "Import failed");
    }
    props.onMethodSelect?.("import");
    emit("method-select", "import");
  } catch (err) {
    error.value = err.message || "Import failed";
  } finally {
    importing.value = false;
  }
}

async function handleImportCliProxyJson() {
  if (!cliProxyJson.value.trim()) {
    error.value = "Please paste CLIProxyAPI auth JSON";
    return;
  }
  importing.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/kiro/import-cli-proxy", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ json: cliProxyJson.value.trim() }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.error || "CLIProxyAPI import failed");
    }
    props.onMethodSelect?.("import-cli-proxy");
    emit("method-select", "import-cli-proxy");
  } catch (err) {
    error.value = err.message || "CLIProxyAPI import failed";
  } finally {
    importing.value = false;
  }
}

function handleIdcContinue() {
  if (!idcStartUrl.value.trim()) {
    error.value = "Please enter your IDC start URL";
    return;
  }
  props.onMethodSelect?.("idc", { startUrl: idcStartUrl.value.trim(), region: idcRegion.value });
  emit("method-select", "idc", { startUrl: idcStartUrl.value.trim(), region: idcRegion.value });
}

async function handleApiKeyImport() {
  if (!apiKey.value.trim()) {
    error.value = "Please enter an API key";
    return;
  }
  importing.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/kiro/api-key", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        apiKey: apiKey.value.trim(),
        region: apiKeyRegion.value.trim() || "us-east-1",
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new Error(data.error || "Import failed");
    }
    props.onMethodSelect?.("api-key");
    emit("method-select", "api-key");
  } catch (err) {
    error.value = err.message || "Import failed";
  } finally {
    importing.value = false;
  }
}

function handleSocialLogin(provider) {
  props.onMethodSelect?.("social", { provider });
  emit("method-select", "social", { provider });
}

function selectBuilderId() {
  props.onMethodSelect?.("builder-id");
  emit("method-select", "builder-id");
}
</script>

<template>
  <Modal :is-open="isOpen" title="Connect Kiro" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <!-- Method Selection -->
      <div v-if="!selectedMethod" class="space-y-3">
        <p class="text-sm text-text-muted mb-4">
          Choose your authentication method:
        </p>

        <!-- AWS Builder ID -->
        <button
          type="button"
          class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="selectBuilderId"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">shield</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">AWS Builder ID</h3>
              <p class="text-sm text-text-muted">
                Recommended for most users. Free AWS account required.
              </p>
            </div>
          </div>
        </button>

        <!-- AWS IAM Identity Center (IDC) -->
        <button
          type="button"
          class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('idc')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">domain</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">AWS IAM Identity Center</h3>
              <p class="text-sm text-text-muted">
                For enterprise users with custom AWS IAM Identity Center.
              </p>
            </div>
          </div>
        </button>

        <!-- AWS API Key -->
        <button
          type="button"
          class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('api-key')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">key</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">API Key</h3>
              <p class="text-sm text-text-muted">
                Use a long-lived Kiro/CodeWhisperer API key (headless auth).
              </p>
            </div>
          </div>
        </button>

        <!-- Google Social Login - HIDDEN -->
        <button
          type="button"
          class="hidden w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('social-google')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">account_circle</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">Google Account</h3>
              <p class="text-sm text-text-muted">
                Login with your Google account (manual callback).
              </p>
            </div>
          </div>
        </button>

        <!-- GitHub Social Login - HIDDEN -->
        <button
          type="button"
          class="hidden w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('social-github')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">code</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">GitHub Account</h3>
              <p class="text-sm text-text-muted">
                Login with your GitHub account (manual callback).
              </p>
            </div>
          </div>
        </button>

        <!-- Import Token -->
        <button
          type="button"
          class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('import')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">upload_file</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">Import Token</h3>
              <p class="text-sm text-text-muted">
                Paste refresh token from Kiro IDE.
              </p>
            </div>
          </div>
        </button>

        <!-- Import CLIProxyAPI JSON -->
        <button
          type="button"
          class="w-full p-4 text-left border border-border rounded-lg hover:bg-sidebar transition-colors"
          @click="handleMethodSelect('import-cli-proxy')"
        >
          <div class="flex items-start gap-3">
            <span class="material-symbols-outlined text-primary mt-0.5">data_object</span>
            <div class="flex-1">
              <h3 class="font-semibold mb-1">Import CLIProxyAPI JSON</h3>
              <p class="text-sm text-text-muted">
                Paste external_idp auth JSON from CLIProxyAPI/Kiro Microsoft login.
              </p>
            </div>
          </div>
        </button>
      </div>

      <!-- IDC Configuration -->
      <div v-else-if="selectedMethod === 'idc'" class="space-y-4">
        <div>
          <label class="block text-sm font-medium mb-2">
            IDC Start URL <span class="text-red-500">*</span>
          </label>
          <Input
            v-model="idcStartUrl"
            placeholder="https://your-org.awsapps.com/start"
            class-name="font-mono text-sm"
          />
          <p class="text-xs text-text-muted mt-1">
            Your organization's AWS IAM Identity Center URL
          </p>
        </div>

        <div>
          <label class="block text-sm font-medium mb-2">
            AWS Region
          </label>
          <Input
            v-model="idcRegion"
            placeholder="us-east-1"
            class-name="font-mono text-sm"
          />
          <p class="text-xs text-text-muted mt-1">
            AWS region for your Identity Center (default: us-east-1)
          </p>
        </div>

        <p v-if="error" class="text-sm text-red-600">{{ error }}</p>

        <div class="flex gap-2">
          <Button full-width @click="handleIdcContinue">
            Continue
          </Button>
          <Button variant="ghost" full-width @click="handleBack">
            Back
          </Button>
        </div>
      </div>

      <!-- API Key -->
      <div v-else-if="selectedMethod === 'api-key'" class="space-y-4">
        <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">info</span>
            <p class="text-sm text-blue-800 dark:text-blue-200">
              Paste a long-lived Kiro/CodeWhisperer API key. It is validated
              against AWS and stored directly as a bearer credential (no refresh).
            </p>
          </div>
        </div>

        <div>
          <label class="block text-sm font-medium mb-2">
            API Key <span class="text-red-500">*</span>
          </label>
          <Input
            v-model="apiKey"
            placeholder="Paste your Kiro API key..."
            class-name="font-mono text-sm"
          />
        </div>

        <div>
          <label class="block text-sm font-medium mb-2">
            AWS Region
          </label>
          <Input
            v-model="apiKeyRegion"
            placeholder="us-east-1"
            class-name="font-mono text-sm"
          />
          <p class="text-xs text-text-muted mt-1">
            AWS region for the key (default: us-east-1)
          </p>
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
        </div>

        <div class="flex gap-2">
          <Button full-width :disabled="importing || !apiKey.trim()" @click="handleApiKeyImport">
            {{ importing ? "Validating..." : "Add API Key" }}
          </Button>
          <Button variant="ghost" full-width @click="handleBack">
            Back
          </Button>
        </div>
      </div>

      <!-- Social Login Info (Google) -->
      <div v-else-if="selectedMethod === 'social-google'" class="space-y-4">
        <div class="bg-amber-50 dark:bg-amber-900/20 p-4 rounded-lg border border-amber-200 dark:border-amber-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-amber-600 dark:text-amber-400">info</span>
            <div class="flex-1 text-sm">
              <p class="font-medium text-amber-900 dark:text-amber-100 mb-1">
                Manual Callback Required
              </p>
              <p class="text-amber-800 dark:text-amber-200">
                After login, you'll need to copy the callback URL from your browser and paste it back here.
              </p>
            </div>
          </div>
        </div>

        <div class="flex gap-2">
          <Button full-width @click="handleSocialLogin('google')">
            Continue with Google
          </Button>
          <Button variant="ghost" full-width @click="handleBack">
            Back
          </Button>
        </div>
      </div>

      <!-- Social Login Info (GitHub) -->
      <div v-else-if="selectedMethod === 'social-github'" class="space-y-4">
        <div class="bg-amber-50 dark:bg-amber-900/20 p-4 rounded-lg border border-amber-200 dark:border-amber-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-amber-600 dark:text-amber-400">info</span>
            <div class="flex-1 text-sm">
              <p class="font-medium text-amber-900 dark:text-amber-100 mb-1">
                Manual Callback Required
              </p>
              <p class="text-amber-800 dark:text-amber-200">
                After login, you'll need to copy the callback URL from your browser and paste it back here.
              </p>
            </div>
          </div>
        </div>

        <div class="flex gap-2">
          <Button full-width @click="handleSocialLogin('github')">
            Continue with GitHub
          </Button>
          <Button variant="ghost" full-width @click="handleBack">
            Back
          </Button>
        </div>
      </div>

      <!-- Import Token -->
      <div v-else-if="selectedMethod === 'import'" class="space-y-4">
        <!-- Auto-detecting state -->
        <div v-if="autoDetecting" class="text-center py-6">
          <div class="size-16 mx-auto mb-4 rounded-full bg-brand-500/10 flex items-center justify-center">
            <span class="material-symbols-outlined text-3xl text-primary animate-spin">
              progress_activity
            </span>
          </div>
          <h3 class="text-lg font-semibold mb-2">Auto-detecting token...</h3>
          <p class="text-sm text-text-muted">
            Reading from AWS SSO cache
          </p>
        </div>

        <!-- Form (shown after auto-detect completes) -->
        <template v-if="!autoDetecting">
          <!-- Success message if auto-detected -->
          <div v-if="autoDetected" class="bg-green-50 dark:bg-green-900/20 p-3 rounded-lg border border-green-200 dark:border-green-800">
            <div class="flex gap-2">
              <span class="material-symbols-outlined text-green-600 dark:text-green-400">check_circle</span>
              <p class="text-sm text-green-800 dark:text-green-200">
                Token auto-detected from Kiro IDE successfully!
              </p>
            </div>
          </div>

          <!-- Info message if not auto-detected -->
          <div v-if="!autoDetected && !error" class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
            <div class="flex gap-2">
              <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">info</span>
              <p class="text-sm text-blue-800 dark:text-blue-200">
                Kiro IDE not detected. Please paste your refresh token manually.
              </p>
            </div>
          </div>

          <div>
            <label class="block text-sm font-medium mb-2">
              Refresh Token <span class="text-red-500">*</span>
            </label>
            <Input
              v-model="refreshToken"
              placeholder="Token will be auto-filled..."
              class-name="font-mono text-sm"
            />
          </div>

          <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
            <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
          </div>

          <div class="flex gap-2">
            <Button full-width :disabled="importing || !refreshToken.trim()" @click="handleImportToken">
              {{ importing ? "Importing..." : "Import Token" }}
            </Button>
            <Button variant="ghost" full-width @click="handleBack">
              Back
            </Button>
          </div>
        </template>
      </div>

      <!-- Import CLIProxyAPI JSON -->
      <div v-else-if="selectedMethod === 'import-cli-proxy'" class="space-y-4">
        <div class="bg-blue-50 dark:bg-blue-900/20 p-3 rounded-lg border border-blue-200 dark:border-blue-800">
          <div class="flex gap-2">
            <span class="material-symbols-outlined text-blue-600 dark:text-blue-400">info</span>
            <p class="text-sm text-blue-800 dark:text-blue-200">
              Paste the Kiro CLIProxyAPI auth JSON containing auth_method=external_idp. Only Microsoft login token endpoints are accepted.
            </p>
          </div>
        </div>

        <div>
          <label class="block text-sm font-medium mb-2">
            CLIProxyAPI Auth JSON <span class="text-red-500">*</span>
          </label>
          <textarea
            v-model="cliProxyJson"
            placeholder='{"auth_method":"external_idp","access_token":"...","refresh_token":"...","client_id":"...","token_endpoint":"https://login.microsoftonline.com/.../oauth2/v2.0/token","profile_arn":"...","scopes":"..."}'
            class="min-h-40 w-full rounded-md border border-border bg-background p-3 font-mono text-sm outline-none focus:border-primary"
          />
        </div>

        <div v-if="error" class="bg-red-50 dark:bg-red-900/20 p-3 rounded-lg border border-red-200 dark:border-red-800">
          <p class="text-sm text-red-600 dark:text-red-400">{{ error }}</p>
        </div>

        <div class="flex gap-2">
          <Button full-width :disabled="importing || !cliProxyJson.trim()" @click="handleImportCliProxyJson">
            {{ importing ? "Importing..." : "Import CLIProxyAPI JSON" }}
          </Button>
          <Button variant="ghost" full-width @click="handleBack">
            Back
          </Button>
        </div>
      </div>
    </div>
  </Modal>
</template>
