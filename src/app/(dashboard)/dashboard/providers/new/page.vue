<!-- ponytail: port 1:1 dari 9router providers/new/page.js. Create POST /api/providers (route terdaftar di proxy.rs.rs) lalu navigasi hanya setelah sukses. OAuth connect tetap disabled: tidak ada endpoint connect generik yang aman di proxy.rs.rs (OAuth per-provider memakai modal khusus, bukan tombol generik halaman ini). Katalog provider diambil dari AI_PROVIDERS. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import { RouterLink, useRouter } from "vue-router";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Input from "@/shared/components/Input.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Select from "@/shared/components/Select.vue";

const router = useRouter();

// Katalog provider nyata dari GET /api/providers/catalog; kosong sampai fetch selesai, error ditampilkan apa adanya.
const catalogProviders = ref([]);
const catalogLoading = ref(true);
const catalogError = ref("");
const catalogList = computed(() => catalogProviders.value
  .filter((p) => p && p.id)
  .map((p) => ({ id: p.id, name: p.name || p.id, color: p.color || "#888888", icon: p.icon || "smart_toy" })));
const providerOptions = computed(() => catalogList.value.map((p) => ({ value: p.id, label: p.name })));
const authMethodOptions = [
  { value: "api_key", label: "API Key" },
  { value: "oauth2", label: "OAuth2" },
];

const formData = ref({ provider: "", authMethod: "api_key", apiKey: "", displayName: "", isActive: true });
const errors = ref({});

const selectedProvider = computed(() => catalogList.value.find((p) => p.id === formData.value.provider));

onMounted(async () => {
  catalogLoading.value = true;
  catalogError.value = "";
  try {
    const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
    if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
    catalogProviders.value = data.providers;
  } catch (error) {
    catalogProviders.value = [];
    catalogError.value = error?.message || "Failed to load providers";
  } finally {
    catalogLoading.value = false;
  }
});

function handleChange(field, value) {
  formData.value = { ...formData.value, [field]: value };
  if (errors.value[field]) errors.value = { ...errors.value, [field]: null };
}
function validate() {
  const newErrors = {};
  if (!formData.value.provider) newErrors.provider = "Please select a provider";
  if (formData.value.authMethod === "api_key" && !formData.value.apiKey) newErrors.apiKey = "API Key is required";
  errors.value = newErrors;
  return Object.keys(newErrors).length === 0;
}

const submitting = ref(false);

async function handleSubmit(event) {
  event.preventDefault();
  if (submitting.value || !validate()) return;
  if (formData.value.authMethod === "oauth2") {
    errors.value = { ...errors.value, submit: "OAuth2 connect is not available on this page; use the provider OAuth flow from its detail page." };
    return;
  }
  submitting.value = true;
  try {
    const payload = {
      provider: formData.value.provider,
      apiKey: formData.value.apiKey,
      name: formData.value.displayName || undefined,
      displayName: formData.value.displayName || undefined,
      isActive: formData.value.isActive,
    };
    const res = await fetch("/api/providers", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) {
      errors.value = { ...errors.value, submit: data.error || `Failed to create provider (${res.status})` };
      return;
    }
    const newId = data.connection?.id || data.connection?.provider || formData.value.provider;
    await router.push(`/dashboard/providers/${encodeURIComponent(newId)}`);
  } catch {
    errors.value = { ...errors.value, submit: "Failed to create provider" };
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <div class="max-w-2xl mx-auto">
    <div class="mb-8">
      <RouterLink
        to="/dashboard/providers"
        class="inline-flex items-center gap-1 text-sm text-text-muted hover:text-primary transition-colors mb-4"
      >
        <span class="material-symbols-outlined text-lg">arrow_back</span>
        Back to Providers
      </RouterLink>
      <h1 class="text-3xl font-semibold tracking-tight">Add New Provider</h1>
      <p class="text-text-muted mt-2">Configure a new AI provider to use with your applications.</p>
    </div>

    <Card>
      <form class="flex flex-col gap-6" @submit="handleSubmit">
        <div v-if="catalogLoading" class="text-sm text-text-muted">Loading providers...</div>
        <div v-else-if="catalogError" role="alert" class="p-4 rounded-lg bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800 text-red-600 dark:text-red-400 text-sm">{{ catalogError }}</div>
        <Select id="new-provider-select" label="Provider" required :options="providerOptions" :value="formData.provider" placeholder="Select a provider" :error="errors.provider || undefined" @change="(v) => handleChange('provider', v)" />

        <div v-if="selectedProvider" class="flex items-center gap-3 p-4 rounded-[14px] lg-inset">
          <div class="size-10 rounded-lg flex items-center justify-center bg-bg border border-border">
            <span class="material-symbols-outlined text-xl" :style="{ color: selectedProvider.color }">{{ selectedProvider.icon }}</span>
          </div>
          <div>
            <p class="font-medium">{{ selectedProvider.name }}</p>
            <p class="text-sm text-text-muted">Selected provider</p>
          </div>
        </div>

        <div class="flex flex-col gap-3">
          <label class="text-sm font-medium">Authentication Method <span class="text-red-500">*</span></label>
          <div class="flex gap-3">
            <button
              v-for="method in authMethodOptions"
              :key="method.value"
              type="button"
              :class="`flex-1 flex items-center justify-center gap-2 p-4 rounded-lg border transition-all ${formData.authMethod === method.value ? 'border-brand-500 bg-brand-500/5 text-primary' : 'border-border hover:border-brand-500/50'}`"
              @click="handleChange('authMethod', method.value)"
            >
              <span class="material-symbols-outlined">{{ method.value === "api_key" ? "key" : "lock" }}</span>
              <span class="font-medium">{{ method.label }}</span>
            </button>
          </div>
        </div>

        <Input
          v-if="formData.authMethod === 'api_key'"
          label="API Key"
          type="password"
          placeholder="Enter your API key"
          :model-value="formData.apiKey"
          :error="errors.apiKey || undefined"
          hint="Your API key will be encrypted and stored securely."
          required
          @update:model-value="handleChange('apiKey', $event)"
        />

        <div v-if="formData.authMethod === 'oauth2'" class="p-4 rounded-[14px] lg-inset">
          <p class="text-sm text-text-muted mb-4">Connect your account using OAuth2 authentication.</p>
          <!-- ponytail: tidak ada endpoint OAuth connect generik yang aman di proxy.rs.rs; OAuth per-provider berjalan dari modal khusus di halaman detail provider. Create dengan metode ini tidak mengirim POST palsu. -->
          <Button type="button" variant="secondary" icon="link" disabled>
            Connect with OAuth2
          </Button>
        </div>

        <Input
          label="Display Name"
          placeholder="e.g., Production API, Dev Environment"
          :model-value="formData.displayName"
          hint="Optional. A friendly name to identify this configuration."
          @update:model-value="handleChange('displayName', $event)"
        />

        <Toggle
          :checked="formData.isActive"
          label="Active"
          description="Enable this provider for use in your applications"
          @change="handleChange('isActive', $event)"
        />

        <div
          v-if="errors.submit"
          class="p-4 rounded-lg bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800 text-red-600 dark:text-red-400 text-sm"
        >
          {{ errors.submit }}
        </div>

        <div class="flex gap-3 pt-4 border-t border-border">
          <RouterLink to="/dashboard/providers" class="flex-1">
            <Button type="button" variant="ghost" full-width>Cancel</Button>
          </RouterLink>
          <Button type="submit" full-width class-name="flex-1" :loading="submitting" :disabled="submitting">
            {{ submitting ? "Creating..." : "Create Provider" }}
          </Button>
        </div>
      </form>
    </Card>
  </div>
</template>
