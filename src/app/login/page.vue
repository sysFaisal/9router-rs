<!-- ponytail: port 1:1 dari 9router src/app/login/page.js -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const password = ref("");
const error = ref("");
const resetHint = ref("");
const retryAfter = ref(0);
const loading = ref(false);
const hasPassword = ref(null);
const authMode = ref("password");
const ssoType = ref("oidc");
const oidcConfigured = ref(false);
const oidcLoginLabel = ref("Sign in with OIDC");
const samlConfigured = ref(false);
const samlLoginLabel = ref("Sign in with SAML SSO");
const mustChange = ref(false);
const newPassword = ref("");

let countdownId = null;
watch(retryAfter, (value) => {
  if (countdownId) clearInterval(countdownId);
  countdownId = null;
  if (value <= 0) return;
  countdownId = setInterval(() => {
    retryAfter.value = retryAfter.value > 0 ? retryAfter.value - 1 : 0;
  }, 1000);
});
onBeforeUnmount(() => { if (countdownId) clearInterval(countdownId); });

onMounted(async () => {
  const controller = new AbortController();
  const timeoutId = setTimeout(() => controller.abort(), 5000);
  const baseUrl = typeof window !== "undefined" ? window.location.origin : "";
  try {
    const res = await fetch(`${baseUrl}/api/auth/status`, { signal: controller.signal });
    clearTimeout(timeoutId);
    if (res.ok) {
      const data = await res.json();
      if (data.authenticated === true || data.requireLogin === false) {
        window.location.assign("/dashboard");
        return;
      }
      hasPassword.value = !!data.hasPassword;
      authMode.value = data.authMode || "password";
      ssoType.value = data.ssoType || "oidc";
      oidcConfigured.value = data.oidcConfigured === true;
      oidcLoginLabel.value = data.oidcLoginLabel || "Sign in with OIDC";
      samlConfigured.value = data.samlConfigured === true;
      samlLoginLabel.value = data.samlLoginLabel || "Sign in with SAML SSO";
    } else {
      hasPassword.value = true;
    }
  } catch {
    clearTimeout(timeoutId);
    hasPassword.value = true;
  }
});

async function handleLogin(event) {
  event.preventDefault();
  loading.value = true;
  error.value = "";
  resetHint.value = "";
  try {
    const res = await fetch("/api/auth/login", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ password: password.value }),
    });
    if (res.ok) {
      const data = await res.json();
      if (data.mustChangePassword) {
        mustChange.value = true;
        return;
      }
      window.location.assign("/dashboard");
    } else {
      const data = await res.json();
      error.value = data.error || "Invalid password";
      if (data.resetHint) resetHint.value = data.resetHint;
      if (data.retryAfter) retryAfter.value = Number(data.retryAfter);
    }
  } catch {
    error.value = "An error occurred. Please try again.";
  } finally {
    loading.value = false;
  }
}

async function handleSetNewPassword(event) {
  event.preventDefault();
  loading.value = true;
  error.value = "";
  try {
    const res = await fetch("/api/settings", {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ currentPassword: password.value, newPassword: newPassword.value }),
    });
    if (res.ok) {
      window.location.assign("/dashboard");
    } else {
      const data = await res.json();
      error.value = data.error || "Failed to set password";
    }
  } catch {
    error.value = "An error occurred. Please try again.";
  } finally {
    loading.value = false;
  }
}

function handleOidcLogin() { window.location.href = "/api/auth/oidc/start"; }
function handleSamlLogin() { window.location.href = "/api/auth/saml/start"; }

const isSsoEnabled = computed(() => ["sso", "oidc", "saml", "both"].includes(authMode.value));
const activeSsoType = computed(() => ssoType.value || (authMode.value === "saml" ? "saml" : "oidc"));
const samlAvailable = computed(() => isSsoEnabled.value && activeSsoType.value === "saml" && samlConfigured.value);
const oidcAvailable = computed(() => isSsoEnabled.value && activeSsoType.value === "oidc" && oidcConfigured.value);
const ssoAvailable = computed(() => samlAvailable.value || oidcAvailable.value);
const passwordAvailable = computed(() => authMode.value === "password" || authMode.value === "both" || !ssoAvailable.value);
</script>

<template>
  <div v-if="hasPassword === null" class="min-h-dvh flex items-center justify-center bg-bg lg-app-shell p-4">
    <div class="text-center">
      <div class="inline-block animate-spin rounded-full h-8 w-8 border-b-2 border-primary" />
      <p class="text-text-muted mt-4">Loading...</p>
    </div>
  </div>

  <div v-else class="min-h-dvh flex items-center justify-center bg-bg lg-stage lg-app-shell p-4 relative overflow-hidden">
    <div class="lg-ambient" aria-hidden="true">
      <span class="lg-blob lg-blob-1" />
      <span class="lg-blob lg-blob-2" />
      <span class="lg-blob lg-blob-3" />
    </div>
    <div class="relative z-10 w-full max-w-md">
      <div class="text-center mb-8">
        <h1 class="text-3xl font-bold text-primary mb-2">9Router</h1>
        <p class="text-text-muted">
          {{
            samlAvailable
              ? "Sign in with SAML 2.0 Single Sign-On"
              : oidcAvailable
                ? "Sign in with your OIDC provider to access the dashboard"
                : "Enter your password to access the dashboard"
          }}
        </p>
      </div>

      <Card>
        <form v-if="mustChange" class="flex flex-col gap-4" @submit="handleSetNewPassword">
          <p class="text-sm text-amber-700 dark:text-amber-400 text-center">
            Set a new password before accessing the dashboard remotely.
          </p>
          <Input
            v-model="newPassword"
            label="New password"
            type="password"
            autocomplete="new-password"
            placeholder="Enter new password"
            required
            autofocus
            :error="error"
          />
          <Button type="submit" variant="primary" class-name="w-full" :loading="loading" :disabled="!newPassword">
            Set password
          </Button>
        </form>

        <div v-else class="flex flex-col gap-4">
          <Button v-if="samlAvailable" type="button" :variant="passwordAvailable ? 'secondary' : 'primary'" class-name="w-full" @click="handleSamlLogin">
            {{ samlLoginLabel }}
          </Button>

          <Button v-if="oidcAvailable" type="button" :variant="passwordAvailable ? 'secondary' : 'primary'" class-name="w-full" @click="handleOidcLogin">
            {{ oidcLoginLabel }}
          </Button>

          <div v-if="ssoAvailable && passwordAvailable" class="h-px bg-border/60" />

          <form v-if="passwordAvailable" class="flex flex-col gap-4" @submit="handleLogin">
            <p v-if="isSsoEnabled && !ssoAvailable" class="text-xs text-amber-700 dark:text-amber-400 text-center">
              {{ activeSsoType === "saml" ? "SAML SSO" : "OIDC" }} login is enabled, but configuration is incomplete. Password login is still available for recovery.
            </p>

            <p v-if="authMode === 'both' && ssoAvailable" class="text-xs text-text-muted text-center">
              Password and {{ activeSsoType === "saml" ? "SAML SSO" : "OIDC" }} login are both enabled.
            </p>

            <div class="flex flex-col gap-2">
              <Input
                v-model="password"
                label="Password"
                type="password"
                autocomplete="current-password"
                placeholder="Enter password"
                required
                :autofocus="!oidcAvailable"
                :error="error"
              />
              <p v-if="retryAfter > 0" role="status" class="text-xs text-amber-700 dark:text-amber-400">
                Locked. Retry in <span class="font-mono">{{ retryAfter }}s</span>.
              </p>
              <p v-if="resetHint" class="text-xs text-text-muted">
                Forgot password? Open <code class="bg-sidebar px-1 rounded">9router</code> CLI on the host → <b>Settings</b> → <b>Reset Password to Default</b>.
              </p>
            </div>

            <Button type="submit" variant="primary" class-name="w-full" :loading="loading" :disabled="retryAfter > 0">
              {{ retryAfter > 0 ? `Wait ${retryAfter}s` : "Login" }}
            </Button>

            <p class="text-xs text-center text-text-muted mt-2">
              Default password is <code class="bg-sidebar px-1 rounded">123456</code>
            </p>
            <p v-if="hasPassword === false" class="text-xs text-center text-amber-700 dark:text-amber-400">
              Security risk: no password set. You will be asked to set one when logging in remotely.
            </p>
          </form>
          <p v-else-if="error" role="alert" class="text-xs text-red-700 dark:text-red-400">{{ error }}</p>
        </div>
      </Card>
    </div>
  </div>
</template>
