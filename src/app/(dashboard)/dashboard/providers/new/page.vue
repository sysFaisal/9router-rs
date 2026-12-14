<!-- ponytail: port 1:1 dari 9router providers/new/page.js. Submit/OAuth asal memanggil API/router -> lokal no-op (tidak ada fetch, tidak ada navigasi sukses palsu); form tetap bisa diisi. Select shared belum terport Vue -> <select> lokal setara. -->
<script setup>
import { computed, ref } from "vue";
import { RouterLink } from "vue-router";
import Button from "@/shared/components/Button.vue";
import Card from "@/shared/components/Card.vue";
import Input from "@/shared/components/Input.vue";
import Toggle from "@/shared/components/Toggle.vue";

// ponytail: static preview; ganti dengan katalog provider asal saat endpoint area ini terport.
const previewProviders = [
  { id: "anthropic", name: "Anthropic", color: "#D97757", icon: "psychology" },
  { id: "openai", name: "OpenAI", color: "#10A37F", icon: "smart_toy" },
  { id: "gemini", name: "Gemini", color: "#4285F4", icon: "auto_awesome" },
  { id: "openrouter", name: "OpenRouter", color: "#F97316", icon: "router" },
  { id: "groq", name: "Groq", color: "#F55036", icon: "bolt" },
  { id: "deepseek", name: "DeepSeek", color: "#4D6BFE", icon: "search" },
];
const providerOptions = previewProviders.map((p) => ({ value: p.id, label: p.name }));
const authMethodOptions = [
  { value: "api_key", label: "API Key" },
  { value: "oauth2", label: "OAuth2" },
];

const formData = ref({ provider: "", authMethod: "api_key", apiKey: "", displayName: "", isActive: true });
const errors = ref({});

const selectedProvider = computed(() => previewProviders.find((p) => p.id === formData.value.provider));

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
// ponytail: submit asal memanggil API + navigasi; static preview -> hanya validasi lokal, tanpa fetch/sukses palsu.
function handleSubmit(event) {
  event.preventDefault();
  validate();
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
        <div class="flex flex-col gap-1.5">
          <label for="new-provider-select" class="text-sm font-medium text-text-main">
            Provider<span class="text-red-500 ml-1">*</span>
          </label>
          <!-- ponytail: Select shared belum terport — <select> lokal setara. -->
          <select
            id="new-provider-select"
            :value="formData.provider"
            class="w-full py-2.5 px-3.5 text-sm text-text-main rounded-[14px] lg-inset focus:outline-none focus:ring-2 focus:ring-brand-500/25 focus:border-brand-500/40"
            @change="handleChange('provider', $event.target.value)"
          >
            <option value="" disabled>Select a provider</option>
            <option v-for="o in providerOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
          </select>
          <p v-if="errors.provider" role="alert" class="text-xs text-red-500 flex items-center gap-1">
            <span aria-hidden="true" class="material-symbols-outlined text-[14px]">error</span>{{ errors.provider }}
          </p>
        </div>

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
          <!-- ponytail: OAuth connect asal memicu login provider; static preview -> disabled no-op. -->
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
          <!-- ponytail: Create asal memanggil API provider; static preview -> disabled no-op. -->
          <Button type="submit" full-width class-name="flex-1" disabled>
            Create Provider
          </Button>
        </div>
      </form>
    </Card>
  </div>
</template>
