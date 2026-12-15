<!-- ponytail: port 1:1 dari 9router src/shared/components/GitLabAuthModal.js — PKCE dikirim ke OAuthModal (provider="gitlab", oauthMeta {baseUrl, clientId, clientSecret}); PAT POST /api/oauth/gitlab/pat. Client secret hanya dikirim ke backend OAuth endpoints, tidak pernah di-log. -->
<script setup>
import { ref } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import OAuthModal from "@/shared/components/OAuthModal.vue";

const GITLAB_COM = "https://gitlab.com";

function getRedirectUri() {
  if (typeof window !== "undefined" && window.location?.origin) return `${window.location.origin}/api/oauth/gitlab/callback`;
  return "http://localhost/callback";
}

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const mode = ref(null);
const baseUrl = ref(GITLAB_COM);
const clientId = ref("");
const clientSecret = ref("");
const pat = ref("");
const loading = ref(false);
const error = ref(null);
const showOAuth = ref(false);
const oauthMeta = ref(null);

function reset() {
  mode.value = null;
  baseUrl.value = GITLAB_COM;
  clientId.value = "";
  clientSecret.value = "";
  pat.value = "";
  error.value = null;
  loading.value = false;
  showOAuth.value = false;
  oauthMeta.value = null;
}

function handleClose() {
  reset();
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

function handleOAuthStart() {
  if (!clientId.value.trim()) {
    error.value = "Client ID is required";
    return;
  }
  error.value = null;
  oauthMeta.value = { baseUrl: baseUrl.value.trim() || GITLAB_COM, clientId: clientId.value.trim(), clientSecret: clientSecret.value.trim() };
  showOAuth.value = true;
}

async function handlePATSubmit() {
  if (!pat.value.trim()) {
    error.value = "Personal Access Token is required";
    return;
  }
  if (loading.value) return;
  loading.value = true;
  error.value = null;
  try {
    const res = await fetch("/api/oauth/gitlab/pat", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token: pat.value.trim(), baseUrl: baseUrl.value.trim() || GITLAB_COM }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok || data.success !== true) {
      error.value = data.error || `GitLab PAT connect failed (${res.status})`;
      return;
    }
    props.onSuccess?.(data);
    emit("success", data);
    handleClose();
  } catch {
    error.value = "GitLab PAT connect failed";
  } finally {
    loading.value = false;
  }
}

function handleOAuthSuccess() {
  props.onSuccess?.();
  emit("success");
  handleClose();
}

function handleOAuthClose() {
  showOAuth.value = false;
  oauthMeta.value = null;
}
</script>

<template>
  <OAuthModal
    v-if="showOAuth && oauthMeta"
    :is-open="true"
    provider="gitlab"
    :provider-info="providerInfo"
    :oauth-meta="oauthMeta"
    :on-success="handleOAuthSuccess"
    :on-close="handleOAuthClose"
    @update:is-open="(v) => { if (!v) handleOAuthClose(); }"
    @close="handleOAuthClose"
  />
  <Modal v-else :is-open="isOpen" title="Connect GitLab Duo" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <template v-if="!mode">
        <p class="text-sm text-text-muted">
          Choose how to authenticate with GitLab Duo:
        </p>
        <div class="grid grid-cols-2 gap-3">
          <button
            type="button"
            class="flex flex-col items-center gap-2 p-4 rounded-lg border border-border hover:border-brand-500 hover:bg-brand-500/5 transition-colors text-left"
            @click="mode = 'oauth'"
          >
            <span class="material-symbols-outlined text-2xl text-primary">lock_open</span>
            <div>
              <p class="text-sm font-medium">OAuth App</p>
              <p class="text-xs text-text-muted">Use a GitLab OAuth application</p>
            </div>
          </button>
          <button
            type="button"
            class="flex flex-col items-center gap-2 p-4 rounded-lg border border-border hover:border-brand-500 hover:bg-brand-500/5 transition-colors text-left"
            @click="mode = 'pat'"
          >
            <span class="material-symbols-outlined text-2xl text-primary">key</span>
            <div>
              <p class="text-sm font-medium">Personal Access Token</p>
              <p class="text-xs text-text-muted">Use a GitLab PAT with api scope</p>
            </div>
          </button>
        </div>
      </template>

      <template v-else-if="mode === 'oauth'">
        <p class="text-xs text-text-muted">
          Create an OAuth app at
          <a :href="`${baseUrl.trim() || GITLAB_COM}/-/profile/applications`" target="_blank" rel="noreferrer" class="text-primary underline">
            GitLab Applications
          </a>
          with redirect URI
          <code class="bg-sidebar px-1 rounded text-xs">{{ getRedirectUri() }}</code>
        </p>
        <Input v-model="baseUrl" label="GitLab Base URL" :placeholder="GITLAB_COM" />
        <Input v-model="clientId" label="Client ID" placeholder="Your OAuth application client ID" />
        <Input v-model="clientSecret" label="Client Secret (optional for PKCE)" placeholder="Leave empty for public PKCE app" />
        <p v-if="error" class="text-sm text-red-500">{{ error }}</p>
        <div class="flex gap-2">
          <Button full-width :disabled="!clientId.trim()" @click="handleOAuthStart">
            Authorize
          </Button>
          <Button variant="ghost" full-width @click="mode = null; error = null">
            Back
          </Button>
        </div>
      </template>

      <template v-else-if="mode === 'pat'">
        <p class="text-xs text-text-muted">
          Create a PAT at
          <a :href="`${baseUrl.trim() || GITLAB_COM}/-/user_settings/personal_access_tokens`" target="_blank" rel="noreferrer" class="text-primary underline">
            GitLab Access Tokens
          </a>
          with scopes: <code class="bg-sidebar px-1 rounded text-xs">api</code>,
          <code class="bg-sidebar px-1 rounded text-xs">read_user</code>, and
          <code class="bg-sidebar px-1 rounded text-xs">ai_features</code>.
        </p>
        <Input v-model="baseUrl" label="GitLab Base URL" :placeholder="GITLAB_COM" />
        <Input v-model="pat" label="Personal Access Token" placeholder="glpat-xxxxxxxxxxxxxxxxxxxx" type="password" autocomplete="off" />
        <p v-if="error" class="text-sm text-red-500">{{ error }}</p>
        <div class="flex gap-2">
          <Button full-width :loading="loading" :disabled="loading || !pat.trim()" @click="handlePATSubmit">
            Connect
          </Button>
          <Button variant="ghost" full-width @click="mode = null; error = null">
            Back
          </Button>
        </div>
      </template>
    </div>
  </Modal>
</template>
