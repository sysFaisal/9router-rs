<!-- ponytail: port 1:1 dari 9router src/app/callback/page.js (Suspense asal tidak perlu di Vue). -->
<script setup>
import { onMounted, ref } from "vue";
import { useRoute } from "vue-router";

const route = useRoute();
const status = ref("processing");

onMounted(() => {
  const searchParams = route.query;
  const code = searchParams.code || null;
  const token = searchParams.token || null;
  const state = searchParams.state || null;
  const error = searchParams.error || null;
  const errorDescription = searchParams.error_description || null;

  const callbackData = {
    code,
    token,
    state,
    error,
    errorDescription,
    fullUrl: window.location.href,
  };

  let relayed = false;

  const expectedOrigins = [
    window.location.origin,
    "http://localhost:1455",
  ];

  if (window.opener) {
    for (const origin of expectedOrigins) {
      try {
        window.opener.postMessage({ type: "oauth_callback", data: callbackData }, origin);
        relayed = true;
      } catch (e) {
        console.log("postMessage failed:", e);
      }
    }
  }

  try {
    const channel = new BroadcastChannel("oauth_callback");
    channel.postMessage(callbackData);
    channel.close();
    relayed = true;
  } catch (e) {
    console.log("BroadcastChannel failed:", e);
  }

  try {
    localStorage.setItem("oauth_callback", JSON.stringify({ ...callbackData, timestamp: Date.now() }));
    relayed = true;
  } catch (e) {
    console.log("localStorage failed:", e);
  }

  void relayed;

  if (error) {
    setTimeout(() => { status.value = "error"; }, 0);
    return;
  }

  if (!(code || token)) {
    setTimeout(() => { status.value = "manual"; }, 0);
    return;
  }

  status.value = "success";
  setTimeout(() => {
    window.close();
    setTimeout(() => { status.value = "done"; }, 500);
  }, 1500);
});

const errorText = () => route.query.error_description || route.query.error || "The authorization was not completed.";
</script>

<template>
  <div class="min-h-screen flex items-center justify-center bg-bg">
    <div class="text-center p-8 max-w-md">
      <template v-if="status === 'processing'">
        <div class="size-16 mx-auto mb-4 rounded-full bg-brand-500/10 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-primary animate-spin">progress_activity</span>
        </div>
        <h1 class="text-xl font-semibold mb-2">Processing...</h1>
        <p class="text-text-muted">Please wait while we complete the authorization.</p>
      </template>

      <template v-else-if="status === 'success' || status === 'done'">
        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-green-600">check_circle</span>
        </div>
        <h1 class="text-xl font-semibold mb-2">Authorization Successful!</h1>
        <p class="text-text-muted">
          {{ status === "success" ? "This window will close automatically..." : "You can close this tab now." }}
        </p>
      </template>

      <template v-else-if="status === 'error'">
        <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-red-600">error</span>
        </div>
        <h1 class="text-xl font-semibold mb-2">Authorization Failed</h1>
        <p class="text-text-muted break-words">{{ errorText() }}</p>
      </template>

      <template v-else-if="status === 'manual'">
        <div class="size-16 mx-auto mb-4 rounded-full bg-yellow-100 dark:bg-yellow-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-yellow-600">info</span>
        </div>
        <h1 class="text-xl font-semibold mb-2">Copy This URL</h1>
        <p class="text-text-muted mb-4">
          Please copy the URL from the address bar and paste it in the application.
        </p>
        <div class="bg-surface border border-border rounded-lg p-3 text-left">
          <code class="text-xs break-all">{{ typeof window !== "undefined" ? window.location.href : "" }}</code>
        </div>
      </template>
    </div>
  </div>
</template>
