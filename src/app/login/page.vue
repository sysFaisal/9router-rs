<!-- ponytail: port 1:1 dari 9router src/app/login/page.js -->
<script setup>
import { computed, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";

const password = ref("");
const error = ref("");
const resetHint = ref("");
const retryAfter = ref(0);
const loading = ref(false);
// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const hasPassword = ref(true);
const authMode = ref("password");
const ssoType = ref("oidc");
const oidcConfigured = ref(false);
const oidcLoginLabel = ref("Sign in with OIDC");
const samlConfigured = ref(false);
const samlLoginLabel = ref("Sign in with SAML SSO");
const mustChange = ref(false);
const newPassword = ref("");

// ponytail: handleLogin asal memanggil API login dan mengirim password — dibuat disabled/no-op di slice statis; password hanya state lokal form, tidak dikirim/disimpan, tidak ada sukses palsu.
function handleLogin(event) { event?.preventDefault(); }

// ponytail: handleSetNewPassword asal mengirim password baru lewat API — dibuat disabled/no-op di slice statis; password baru hanya state lokal form, tidak dikirim/disimpan, tidak ada sukses palsu.
function handleSetNewPassword(event) { event?.preventDefault(); }

// ponytail: handleOidcLogin/handleSamlLogin asal mengarahkan browser ke endpoint SSO asal — dibuat no-op di slice statis; tombol tetap mengikuti kondisi asal (tidak tampil bila tidak terkonfigurasi).
function handleOidcLogin() {}
function handleSamlLogin() {}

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
          <!-- ponytail: Set password asal mengirim password baru lewat API; static preview -> disabled no-op. -->
          <Button type="submit" variant="primary" class-name="w-full" :loading="loading" disabled>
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

            <!-- ponytail: Login asal mengirim password lewat API; static preview -> disabled no-op. -->
            <Button type="submit" variant="primary" class-name="w-full" :loading="loading" disabled>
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
