<!-- ponytail: port 1:1 dari 9router src/shared/components/OAuthModal.js — GET {provider}/authorize|device-code|start-proxy, popup/manual callback, POST exchange|poll|manual-code|register-session, GET poll-status|ide-status, stop-proxy on close. Tokens/codes only sent to backend endpoints, never rendered/logged. -->
<script setup>
import { computed, ref, watch } from "vue";
import Modal from "@/shared/components/Modal.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// Providers using the dynamic-port local callback proxy.
// Browser OAuth: popup → auto callback → auto exchange → poll-status.
const PROXY_OAUTH_PROVIDERS = new Set(["trae", "windsurf", "zed", "google-ai-plan"]);

// Providers offering a paste-token fallback (import-token flow).
// UX warns if the IDE (which issues the token) is not installed.
const PASTE_TOKEN_PROVIDERS = {
  trae: {
    label: "Cloud-IDE-JWT",
    instructions:
      "Sign in at trae.ai (or solo.trae.ai), open DevTools → Network, copy the Cloud-IDE-JWT token from any request's Authorization header (~14-day lifetime).",
    placeholder: "Paste Cloud-IDE-JWT here...",
    ideName: "Trae",
    ideOptional: true, // token can be grabbed from DevTools without the IDE
  },
  windsurf: {
    label: "Windsurf API key",
    instructions:
      "In the Windsurf/VS Code IDE, run the \"Windsurf: Provide Auth Token\" command, then copy the displayed sk-ws-... key.",
    placeholder: "Paste sk-ws-... key here...",
    ideName: "Windsurf",
    ideOptional: false,
  },
};

const DEVICE_CODE_PROVIDERS = [
  "github",
  "kiro",
  "kimi",
  "kimi-coding",
  "kilocode",
  "codebuddy-cn",
  "codebuddy-intl",
  "qoder",
  "qoder-cn",
  "grok-cli",
  "muse",
  "glm",
  "minimax-code",
  "minimax-code-global",
  "nous",
];

const props = defineProps({
  isOpen: { type: Boolean, default: false },
  provider: { type: String, default: undefined },
  providerInfo: { type: Object, default: undefined },
  onSuccess: { type: Function, default: undefined },
  onClose: { type: Function, default: undefined },
  /** Extra metadata passed to /authorize and /exchange (e.g. gitlab clientId/baseUrl) */
  oauthMeta: { type: Object, default: undefined },
  /** Optional Kiro IDC config for AWS IAM Identity Center device flow */
  idcConfig: {
    type: Object,
    default: undefined,
  },
  /** When set, the OAuth result refreshes this existing connection instead of adding one */
  reconnectConnectionId: { type: String, default: undefined },
});

const emit = defineEmits(["close", "success", "update:isOpen"]);

const step = ref("waiting"); // waiting | input | success | error
const authData = ref(null);
const callbackUrl = ref("");
const error = ref(null);
const isDeviceCode = ref(false);
const deviceData = ref(null);
const polling = ref(false);
// trae/windsurf: choose between browser OAuth (proxy) and paste-token (import)
const authMode = ref("browser"); // "browser" | "paste-token"
const pasteToken = ref("");
const ideStatus = ref(null);
const isLocalhost = ref(false);
const placeholderUrl = ref("/callback?code=...");

const { copied, copy } = useCopyToClipboard();

let popupRef = null;
let pollingAborted = false;
let opened = false;
let callbackProcessed = false;
const flowRef = { proxyStarted: false, proxyProvider: null, stopSent: false };

if (typeof window !== "undefined") {
  isLocalhost.value =
    window.location.hostname === "localhost" || window.location.hostname === "127.0.0.1";
  placeholderUrl.value = `${window.location.origin}/callback?code=...`;
}

const isXaiProvider = computed(() => props.provider === "xai");
const isKimchiProvider = computed(() => props.provider === "kimchi");
const deviceLoginUrl = computed(() => deviceData.value?.verification_uri_complete || deviceData.value?.verification_uri || "");
const modalTitle = computed(() =>
  props.reconnectConnectionId
    ? `Reconnect ${props.providerInfo?.name}`
    : isXaiProvider.value
      ? "Connect Grok Build OAuth"
      : `Connect ${props.providerInfo?.name}`,
);
const manualPlaceholder = computed(() =>
  isXaiProvider.value
    ? "http://127.0.0.1:56121/callback?code=... or copied code"
    : isKimchiProvider.value
      ? `${placeholderUrl.value.replace("code=...", "token=...")} or copied token`
      : placeholderUrl.value,
);

function notifySuccess() {
  props.onSuccess?.();
  emit("success");
}

// Exchange tokens
async function exchangeTokens(code, state) {
  if (!authData.value) return;
  try {
    const res = await fetch(`/api/oauth/${props.provider}/exchange`, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code,
        redirectUri: authData.value.redirectUri,
        codeVerifier: authData.value.codeVerifier,
        state,
        // Zed: thread the login attempt's system_id so the stored
        // connection keeps the id sent to zed.dev (see register-session).
        ...(authData.value.systemId ? { systemId: authData.value.systemId } : {}),
        ...(props.oauthMeta ? { meta: props.oauthMeta } : {}),
        ...(props.reconnectConnectionId ? { reconnectConnectionId: props.reconnectConnectionId } : {}),
      }),
    });

    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `Exchange failed (${res.status})`);

    step.value = "success";
    notifySuccess();
  } catch (err) {
    error.value = err.message;
    step.value = "error";
  }
}

async function completeXaiManualCode(code) {
  if (!authData.value?.state) return;
  try {
    const res = await fetch("/api/oauth/xai/manual-code", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code, state: authData.value.state }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `Manual code exchange failed (${res.status})`);

    step.value = "success";
    notifySuccess();
  } catch (err) {
    error.value = err.message;
    step.value = "error";
  }
}

// Poll for device code token
async function startPolling(deviceCode, codeVerifier, interval, extraData, deadlineMs) {
  pollingAborted = false;
  polling.value = true;
  const deadline = Date.now() + (Number.isFinite(deadlineMs) && deadlineMs > 0 ? deadlineMs : 120_000);

  while (Date.now() < deadline) {
    if (pollingAborted) {
      polling.value = false;
      return;
    }

    await new Promise((r) => setTimeout(r, interval * 1000));

    if (pollingAborted) {
      polling.value = false;
      return;
    }

    try {
      const res = await fetch(`/api/oauth/${props.provider}/poll`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          deviceCode,
          codeVerifier,
          extraData,
          ...(props.reconnectConnectionId ? { reconnectConnectionId: props.reconnectConnectionId } : {}),
        }),
      });

      const data = await res.json().catch(() => ({}));
      if (!res.ok && data.error && data.error !== "authorization_pending" && data.error !== "slow_down") {
        throw new Error(data.errorDescription || data.error);
      }

      if (data.success) {
        pollingAborted = true;
        step.value = "success";
        polling.value = false;
        notifySuccess();
        return;
      }

      if (data.error === "expired_token" || data.error === "access_denied" || data.fatal) {
        throw new Error(data.errorDescription || data.error);
      }

      if (data.error === "slow_down") {
        interval = Math.min(interval + 5, 30);
      }
    } catch (err) {
      error.value = err.message;
      step.value = "error";
      polling.value = false;
      return;
    }
  }

  error.value = "Authorization timeout";
  step.value = "error";
  polling.value = false;
}

// Stop the proxy owned by THIS modal session, at most once.
function stopOwnedProxy() {
  if (flowRef.proxyStarted && !flowRef.stopSent && flowRef.proxyProvider) {
    flowRef.stopSent = true;
    fetch(`/api/oauth/${flowRef.proxyProvider}/stop-proxy`, { credentials: "same-origin" }).catch(() => {});
  }
}

// Trae/Windsurf/Zed proxy OAuth flow: dynamic-port local callback → auto exchange.
async function startProxyFlow(providerId) {
  const startRes = await fetch(`/api/oauth/${providerId}/start-proxy`, { credentials: "same-origin" });
  const startData = await startRes.json().catch(() => ({}));
  if (!startRes.ok || !startData.success || !startData.callbackUrl) {
    throw new Error(startData.reason || startData.error || `Failed to start ${providerId} callback server`);
  }
  flowRef.proxyStarted = true;
  flowRef.proxyProvider = providerId;
  flowRef.stopSent = false;
  if (!props.isOpen) {
    stopOwnedProxy();
    return;
  }
  const authorizeUrl = new URL(`/api/oauth/${providerId}/authorize`, window.location.origin);
  authorizeUrl.searchParams.set("redirect_uri", startData.callbackUrl);
  const authRes = await fetch(authorizeUrl, { credentials: "same-origin" });
  const nextAuthData = await authRes.json().catch(() => ({}));
  if (!authRes.ok) {
    stopOwnedProxy();
    throw new Error(nextAuthData.error || `Authorize failed (${authRes.status})`);
  }
  if (!props.isOpen) {
    stopOwnedProxy();
    return;
  }
  // Zed also passes code_verifier (encodes the RSA private key for decrypt)
  // + systemId; sent via POST body so secrets never land in URL/query logs.
  const regBody = { state: nextAuthData.state };
  if (nextAuthData.codeVerifier) regBody.codeVerifier = nextAuthData.codeVerifier;
  if (nextAuthData.systemId) regBody.systemId = nextAuthData.systemId;
  if (providerId === "google-ai-plan") regBody.redirectUri = startData.callbackUrl;
  const regRes = await fetch(`/api/oauth/${providerId}/register-session`, {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(regBody),
  });
  let regData = null;
  try {
    regData = await regRes.json();
  } catch {
    regData = null;
  }
  if (!regRes.ok || regData?.success === false) {
    stopOwnedProxy();
    throw new Error(regData?.error || "Failed to register login session; please retry");
  }
  if (!props.isOpen) return;
  authData.value = { ...nextAuthData, proxyProvider: providerId };
  step.value = "waiting";
  popupRef = window.open(nextAuthData.authUrl, "oauth_popup", "width=600,height=700");
  if (!popupRef) step.value = "input"; // popup blocked → fall back to manual paste
}

async function startOAuthFlow() {
  if (!props.provider) return;
  callbackProcessed = false;
  pollingAborted = false;
  try {
    error.value = null;

    if (PROXY_OAUTH_PROVIDERS.has(props.provider) && authMode.value === "browser") {
      await startProxyFlow(props.provider);
      return;
    }

    if (DEVICE_CODE_PROVIDERS.includes(props.provider)) {
      isDeviceCode.value = true;
      step.value = "waiting";

      const deviceCodeUrl = new URL(`/api/oauth/${props.provider}/device-code`, window.location.origin);
      if (props.provider === "kiro" && props.idcConfig?.startUrl) {
        deviceCodeUrl.searchParams.set("start_url", props.idcConfig.startUrl);
        if (props.idcConfig.region) {
          deviceCodeUrl.searchParams.set("region", props.idcConfig.region);
        }
        deviceCodeUrl.searchParams.set("auth_method", "idc");
      }
      const res = await fetch(deviceCodeUrl.toString(), { credentials: "same-origin" });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `Device code request failed (${res.status})`);

      deviceData.value = data;

      const verifyUrl = data.verification_uri_complete || data.verification_uri;
      if (verifyUrl) window.open(verifyUrl, "_blank", "noopener,noreferrer");

      const extraData =
        props.provider === "kiro"
          ? {
              _clientId: data._clientId,
              _clientSecret: data._clientSecret,
              _region: data._region,
              _authMethod: data._authMethod,
              _startUrl: data._startUrl,
            }
          : props.provider === "qoder" || props.provider === "qoder-cn"
            ? {
                _qoderNonce: data._qoderNonce,
                _qoderMachineId: data._qoderMachineId,
                _qoderVerifier: data.codeVerifier,
              }
            : props.provider === "kimi" || props.provider === "kimi-coding"
              ? { _kimiDeviceId: data._kimiDeviceId }
              : props.provider === "glm"
                ? { _zcodePollToken: data._zcodePollToken }
                : props.provider === "minimax-code" || props.provider === "minimax-code-global"
                  ? { _minimaxPollByUser: data._minimaxPollByUser }
                  : null;
      startPolling(
        data.device_code || data.user_code,
        data.codeVerifier,
        data.interval || 5,
        extraData,
        Number.isFinite(data.expires_in) && data.expires_in > 0 ? data.expires_in * 1000 : undefined,
      );
      return;
    }

    const appPort = window.location.port || (window.location.protocol === "https:" ? "443" : "80");
    let redirectUri;
    if (props.provider === "codex") {
      redirectUri = "http://localhost:1455/auth/callback";
    } else if (props.provider === "xai") {
      redirectUri = "http://127.0.0.1:56121/callback";
    } else {
      redirectUri = `http://localhost:${appPort}/callback`;
    }

    const authorizeUrl = new URL(`/api/oauth/${props.provider}/authorize`, window.location.origin);
    authorizeUrl.searchParams.set("redirect_uri", redirectUri);
    if (props.oauthMeta) {
      Object.entries(props.oauthMeta).forEach(([k, v]) => {
        if (v) authorizeUrl.searchParams.set(k, v);
      });
    }
    const res = await fetch(authorizeUrl.toString(), { credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `Authorize failed (${res.status})`);

    let codexProxyActive = false;
    let codexServerSide = false;
    if (props.provider === "codex") {
      try {
        const proxyUrl = new URL(`/api/oauth/codex/start-proxy`, window.location.origin);
        proxyUrl.searchParams.set("app_port", appPort);
        proxyUrl.searchParams.set("state", data.state);
        proxyUrl.searchParams.set("code_verifier", data.codeVerifier);
        proxyUrl.searchParams.set("redirect_uri", redirectUri);
        const proxyRes = await fetch(proxyUrl.toString(), { credentials: "same-origin" });
        const proxyData = await proxyRes.json().catch(() => ({}));
        codexProxyActive = proxyData.success;
        codexServerSide = !!proxyData.serverSide;
      } catch {
        codexProxyActive = false;
      }
    }

    let xaiProxyActive = false;
    let xaiServerSide = false;
    if (props.provider === "xai") {
      try {
        const proxyUrl = new URL(`/api/oauth/xai/start-proxy`, window.location.origin);
        proxyUrl.searchParams.set("app_port", appPort);
        proxyUrl.searchParams.set("state", data.state);
        proxyUrl.searchParams.set("code_verifier", data.codeVerifier);
        proxyUrl.searchParams.set("redirect_uri", redirectUri);
        const proxyRes = await fetch(proxyUrl.toString(), { credentials: "same-origin" });
        const proxyData = await proxyRes.json().catch(() => ({}));
        xaiProxyActive = proxyData.success;
        xaiServerSide = !!proxyData.serverSide;
        if (!xaiProxyActive && proxyData.reason === "port_busy") {
          throw new Error("Port 56121 in use; close the conflicting process and retry");
        }
      } catch (e) {
        if (e?.message) throw e;
        xaiProxyActive = false;
      }
    }

    authData.value = { ...data, redirectUri, codexServerSide, xaiServerSide };

    if ((props.provider === "codex" && codexProxyActive) || (props.provider === "xai" && xaiProxyActive)) {
      flowRef.proxyStarted = true;
      flowRef.proxyProvider = props.provider;
      flowRef.stopSent = false;
    }

    if (!data.authUrl) {
      if (data.flowType === "device_code") {
        throw new Error(
          `Provider ${props.provider} uses device-code login but is not wired in the OAuth modal device-code list`,
        );
      }
      throw new Error("No authorization URL returned from OAuth provider");
    }

    if (props.provider === "codex" && codexProxyActive) {
      step.value = "waiting";
      popupRef = window.open(data.authUrl, "oauth_popup", "width=600,height=700");
      if (!popupRef) {
        step.value = "input";
      }
    } else if (props.provider === "xai" && xaiProxyActive) {
      step.value = "waiting";
      popupRef = window.open(data.authUrl, "oauth_popup", "width=600,height=700");
      if (!popupRef) {
        step.value = "input";
      }
    } else if (!isLocalhost.value || props.provider === "codex" || props.provider === "xai") {
      step.value = "input";
      window.open(data.authUrl, "_blank");
    } else {
      step.value = "waiting";
      popupRef = window.open(data.authUrl, "oauth_popup", "width=600,height=700");
      if (!popupRef) {
        step.value = "input";
      }
    }
  } catch (err) {
    error.value = err.message;
    step.value = "error";
  }
}

// Reset state and start OAuth when modal opens — exactly once per open.
watch(
  () => [props.isOpen, props.provider],
  ([open, provider]) => {
    if (!open || !provider) return;
    if (opened) return;
    opened = true;
    authData.value = null;
    callbackUrl.value = "";
    error.value = null;
    isDeviceCode.value = false;
    deviceData.value = null;
    polling.value = false;
    authMode.value = "browser";
    pasteToken.value = "";
    ideStatus.value = null;
    pollingAborted = false;
    flowRef.proxyStarted = false;
    flowRef.proxyProvider = null;
    flowRef.stopSent = false;
    if (PASTE_TOKEN_PROVIDERS[provider]) {
      fetch(`/api/oauth/${provider}/ide-status`, { credentials: "same-origin" })
        .then((r) => r.json())
        .then((data) => {
          ideStatus.value = data;
        })
        .catch(() => {
          ideStatus.value = { installed: false, path: null };
        });
    }
    startOAuthFlow();
  },
  { immediate: true },
);

// Cleanup when the modal closes: abort polling and stop the owned proxy exactly once.
watch(
  () => props.isOpen,
  (open) => {
    if (open) return;
    pollingAborted = true;
    opened = false;
    stopOwnedProxy();
    flowRef.proxyStarted = false;
    flowRef.proxyProvider = null;
    flowRef.stopSent = false;
  },
);

// Server-side proxy mode (codex/xai fixed-port + trae/windsurf/zed/google-ai-plan dynamic-port):
// poll status until the proxy auto-exchanges and saves the connection.
watch(authData, (data, _prev, onCleanup) => {
  const pollProvider = data?.codexServerSide
    ? "codex"
    : data?.xaiServerSide
      ? "xai"
      : data?.proxyProvider
        ? data.proxyProvider
        : null;
  if (!pollProvider || !data?.state) return;
  if (callbackProcessed) return;
  let cancelled = false;
  let attempts = 0;
  const MAX_ATTEMPTS = 200;

  const tick = async () => {
    if (cancelled || callbackProcessed) return;
    attempts += 1;
    try {
      const res = await fetch(`/api/oauth/${pollProvider}/poll-status?state=${encodeURIComponent(data.state)}`, {
        credentials: "same-origin",
      });
      const pollData = await res.json().catch(() => ({}));
      if (cancelled || callbackProcessed) return;
      if (pollData.status === "done") {
        callbackProcessed = true;
        step.value = "success";
        notifySuccess();
        return;
      }
      if (pollData.status === "error") {
        callbackProcessed = true;
        error.value = pollData.error || "Authentication failed";
        step.value = "error";
        return;
      }
    } catch {
      // Network error, keep polling
    }
    if (attempts >= MAX_ATTEMPTS) {
      callbackProcessed = true;
      error.value = "Authentication timeout";
      step.value = "error";
      return;
    }
    setTimeout(tick, 1500);
  };
  const timer = setTimeout(tick, 1500);
  onCleanup(() => {
    cancelled = true;
    clearTimeout(timer);
  });
});

// Listen for OAuth callback via postMessage / BroadcastChannel / localStorage.
watch(authData, (data, _prev, onCleanup) => {
  if (!data) return;
  callbackProcessed = false;

  const handleCallback = async (cb) => {
    if (callbackProcessed) return;

    const { code, token, state, error: callbackError, errorDescription } = cb || {};

    if (callbackError) {
      callbackProcessed = true;
      error.value = errorDescription || callbackError;
      step.value = "error";
      return;
    }

    if (token || code) {
      callbackProcessed = true;
      await exchangeTokens(token || code, state);
    }
  };

  const handleMessage = (event) => {
    const cbLocalhost = event.origin.includes("localhost") || event.origin.includes("127.0.0.1");
    const isSameOrigin = event.origin === window.location.origin;
    if (!cbLocalhost && !isSameOrigin) return;

    if (event.data?.type === "oauth_callback") {
      handleCallback(event.data.data);
    }
  };
  window.addEventListener("message", handleMessage);

  let channel;
  try {
    channel = new BroadcastChannel("oauth_callback");
    channel.onmessage = (event) => handleCallback(event.data);
  } catch {
    channel = null;
  }

  const handleStorage = (event) => {
    if (event.key === "oauth_callback" && event.newValue) {
      try {
        const parsed = JSON.parse(event.newValue);
        handleCallback(parsed);
        localStorage.removeItem("oauth_callback");
      } catch {
        // Failed to parse localStorage data — ignore
      }
    }
  };
  window.addEventListener("storage", handleStorage);

  try {
    const stored = localStorage.getItem("oauth_callback");
    if (stored) {
      const parsed = JSON.parse(stored);
      if (parsed.timestamp && Date.now() - parsed.timestamp < 30000) {
        handleCallback(parsed);
      }
      localStorage.removeItem("oauth_callback");
    }
  } catch {
    // localStorage may be unavailable — ignore silently
  }

  onCleanup(() => {
    window.removeEventListener("message", handleMessage);
    window.removeEventListener("storage", handleStorage);
    if (channel) channel.close();
  });
});

async function handleManualSubmit() {
  try {
    error.value = null;

    if (authMode.value === "paste-token" && PASTE_TOKEN_PROVIDERS[props.provider]) {
      const token = pasteToken.value.trim();
      if (!token) throw new Error("Missing token");
      const res = await fetch(`/api/oauth/${props.provider}/exchange`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ code: token }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `Exchange failed (${res.status})`);
      step.value = "success";
      notifySuccess();
      return;
    }

    const input = callbackUrl.value.trim();

    if (PROXY_OAUTH_PROVIDERS.has(props.provider) && input) {
      const res = await fetch(`/api/oauth/${props.provider}/exchange`, {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          code: input,
          state: authData.value?.state,
          ...(authData.value?.redirectUri ? { redirectUri: authData.value.redirectUri } : {}),
          ...(authData.value?.codeVerifier ? { codeVerifier: authData.value.codeVerifier } : {}),
          ...(authData.value?.systemId ? { systemId: authData.value.systemId } : {}),
        }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || `Exchange failed (${res.status})`);
      step.value = "success";
      notifySuccess();
      return;
    }

    if (input.startsWith("eyJ") && input.includes(".")) {
      await exchangeTokens(input, null);
      return;
    }

    if (props.provider === "xai" && input && !input.includes("://") && !input.includes("?") && !input.includes("code=")) {
      await completeXaiManualCode(input);
      return;
    }

    if (props.provider === "kimchi" && input && !input.includes("://") && !input.includes("?")) {
      await exchangeTokens(input, null);
      return;
    }

    const url = new URL(input);
    const code = url.searchParams.get("code");
    const token = url.searchParams.get("token");
    const state = url.searchParams.get("state");
    const errorParam = url.searchParams.get("error");

    if (errorParam) {
      throw new Error(url.searchParams.get("error_description") || errorParam);
    }

    if (!code && !token) {
      throw new Error(
        props.provider === "xai"
          ? "Paste the callback URL or copied xAI code"
          : props.provider === "kimchi"
            ? "No Kimchi token found in URL"
            : "No authorization code found in URL",
      );
    }

    await exchangeTokens(token || code, state);
  } catch (err) {
    error.value = err.message;
    step.value = "error";
  }
}

function handleClose() {
  pollingAborted = true;
  stopOwnedProxy();
  props.onClose?.();
  emit("update:isOpen", false);
  emit("close");
}

function setBrowserMode() {
  authMode.value = "browser";
  error.value = null;
  step.value = "waiting";
  startOAuthFlow();
}

function setPasteTokenMode() {
  authMode.value = "paste-token";
  error.value = null;
  step.value = "input";
}

function openDeviceLoginUrl() {
  if (deviceLoginUrl.value) window.open(deviceLoginUrl.value, "_blank", "noopener,noreferrer");
}
</script>

<template>
  <Modal v-if="provider && providerInfo" :is-open="isOpen" :title="modalTitle" size="lg" @close="handleClose">
    <div class="flex flex-col gap-4">
      <!-- Proxy OAuth (trae/windsurf/zed): browser flow; paste-token only when configured -->
      <template v-if="PROXY_OAUTH_PROVIDERS.has(provider) && (step === 'waiting' || step === 'input' || step === 'error')">
        <template v-if="PASTE_TOKEN_PROVIDERS[provider]">
          <div class="flex gap-2">
            <button
              type="button"
              :class="`flex-1 rounded-lg border px-3 py-2 text-sm transition-colors ${authMode === 'browser' ? 'border-primary bg-primary/10 text-primary' : 'border-border text-text-muted hover:text-primary'}`"
              @click="setBrowserMode"
            >
              🌐 Sign in with browser
            </button>
            <button
              type="button"
              :class="`flex-1 rounded-lg border px-3 py-2 text-sm transition-colors ${authMode === 'paste-token' ? 'border-primary bg-primary/10 text-primary' : 'border-border text-text-muted hover:text-primary'}`"
              @click="setPasteTokenMode"
            >
              🔑 Paste token
            </button>
          </div>
        </template>

        <template v-if="authMode === 'browser'">
          <template v-if="step === 'waiting'">
            <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
              <span class="material-symbols-outlined text-base text-primary animate-spin">progress_activity</span>
              <span class="text-sm">Waiting for browser authorization…</span>
            </div>
          </template>
          <template v-if="step === 'input'">
            <div class="space-y-3">
              <p class="text-sm text-text-muted">
                Popup was blocked. After authorizing in the browser, paste the full callback URL here:
              </p>
              <Input
                v-model="callbackUrl"
                placeholder="http://127.0.0.1:.../callback?..."
                class-name="font-mono text-xs"
              />
              <div class="flex gap-2">
                <Button full-width :disabled="!callbackUrl" @click="handleManualSubmit">Connect</Button>
                <Button variant="ghost" full-width @click="handleClose">Cancel</Button>
              </div>
            </div>
          </template>
        </template>

        <template v-if="authMode === 'paste-token' && PASTE_TOKEN_PROVIDERS[provider]">
          <div class="space-y-3">
            <div
              v-if="ideStatus && !ideStatus.installed"
              :class="`px-3 py-2 rounded-lg text-sm ${PASTE_TOKEN_PROVIDERS[provider].ideOptional ? 'bg-blue-500/10 text-blue-700 dark:text-blue-300' : 'bg-yellow-500/10 text-yellow-600 dark:text-yellow-300'}`"
            >
              {{ PASTE_TOKEN_PROVIDERS[provider].ideName }} IDE not detected.
              <template v-if="PASTE_TOKEN_PROVIDERS[provider].ideOptional">
                You can still grab the token from DevTools.
              </template>
              <template v-else>
                Install {{ PASTE_TOKEN_PROVIDERS[provider].ideName }} IDE to get the token, or use "Sign in with browser".
              </template>
            </div>
            <p class="text-sm text-text-muted">{{ PASTE_TOKEN_PROVIDERS[provider].instructions }}</p>
            <Input
              v-model="pasteToken"
              :placeholder="PASTE_TOKEN_PROVIDERS[provider].placeholder"
              class-name="font-mono text-xs"
            />
            <div class="flex gap-2">
              <Button full-width :disabled="!pasteToken" @click="handleManualSubmit">Connect</Button>
              <Button variant="ghost" full-width @click="handleClose">Cancel</Button>
            </div>
          </div>
        </template>
      </template>

      <!-- Waiting + Manual Input combined (non-device-code, non-proxy) -->
      <template v-if="(step === 'waiting' || step === 'input') && !isDeviceCode && !PROXY_OAUTH_PROVIDERS.has(provider)">
        <!-- Option A: Auto via popup -->
        <div class="flex items-center gap-2 px-3 py-2 border border-border rounded-lg bg-sidebar/50">
          <span class="material-symbols-outlined text-base text-primary animate-spin">
            progress_activity
          </span>
          <span class="text-sm">
            {{ isXaiProvider ? "Waiting for Grok Build OAuth…" : "Waiting for popup authorization…" }}
          </span>
        </div>

        <!-- Divider -->
        <div class="flex items-center gap-3 my-1">
          <div class="flex-1 h-px bg-border" />
          <span class="text-xs text-text-muted uppercase tracking-wider">Or paste callback URL manually</span>
          <div class="flex-1 h-px bg-border" />
        </div>

        <!-- Option B: Manual paste -->
        <div class="space-y-4">
          <div>
            <p class="text-sm font-medium mb-2">
              Step 1: Open this {{ isXaiProvider ? "Grok Build OAuth URL" : "URL" }} in your browser
            </p>
            <div class="flex gap-2">
              <Input :model-value="authData?.authUrl || ''" readonly class-name="flex-1 font-mono text-xs" />
              <Button variant="secondary" :icon="copied === 'auth_url' ? 'check' : 'content_copy'" :disabled="!authData?.authUrl" @click="copy(authData?.authUrl, 'auth_url')">
                Copy
              </Button>
            </div>
          </div>

          <div>
            <p class="text-sm font-medium mb-2">
              Step 2: Paste the {{ provider === 'xai' ? "callback URL or copied code" : isKimchiProvider ? "callback URL or copied token" : "callback URL" }} here
            </p>
            <p class="text-xs text-text-muted mb-2">
              <template v-if="provider === 'xai'">
                If xAI shows a code instead of redirecting, paste that code here.
              </template>
              <template v-else-if="isKimchiProvider">
                After authorization, copy the full callback URL or token from your browser.
              </template>
              <template v-else>
                After authorization, copy the full URL from your browser.
              </template>
            </p>
            <Input
              v-model="callbackUrl"
              :placeholder="manualPlaceholder"
              class-name="font-mono text-xs"
            />
          </div>
        </div>

        <div class="flex gap-2">
          <Button full-width :disabled="!callbackUrl" @click="handleManualSubmit">
            Connect
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </template>

      <!-- Device Code Flow - Waiting -->
      <template v-if="step === 'waiting' && isDeviceCode && deviceData">
        <div class="text-center py-4">
          <p class="text-sm text-text-muted mb-4">
            Visit the login URL below and authorize:
          </p>
          <div class="bg-sidebar p-4 rounded-lg mb-4">
            <p class="text-xs text-text-muted mb-1">Login URL</p>
            <div class="flex items-center gap-2">
              <code class="flex-1 text-sm break-all">{{ deviceLoginUrl }}</code>
              <Button
                size="sm"
                variant="ghost"
                :icon="copied === 'login_url' ? 'check' : 'content_copy'"
                :disabled="!deviceLoginUrl"
                @click="copy(deviceLoginUrl, 'login_url')"
              />
              <Button
                size="sm"
                variant="ghost"
                icon="open_in_new"
                :disabled="!deviceLoginUrl"
                @click="openDeviceLoginUrl"
              >
                Open
              </Button>
            </div>
          </div>
          <div v-if="deviceData.user_code" class="bg-primary/10 p-4 rounded-lg">
            <p class="text-xs text-text-muted mb-1">Your Code</p>
            <div class="flex items-center justify-center gap-2">
              <p class="text-2xl font-mono font-bold text-primary">{{ deviceData.user_code }}</p>
              <Button
                size="sm"
                variant="ghost"
                :icon="copied === 'user_code' ? 'check' : 'content_copy'"
                @click="copy(deviceData.user_code, 'user_code')"
              />
            </div>
          </div>
        </div>
        <div v-if="polling" class="flex items-center justify-center gap-2 text-sm text-text-muted">
          <span class="material-symbols-outlined animate-spin">progress_activity</span>
          Waiting for authorization...
        </div>
      </template>

      <!-- Success Step -->
      <div v-if="step === 'success'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-green-100 dark:bg-green-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-green-600">check_circle</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connected Successfully!</h3>
        <p class="text-sm text-text-muted mb-4">
          Your {{ providerInfo.name }} account has been connected.
        </p>
        <Button full-width @click="handleClose">
          Done
        </Button>
      </div>

      <!-- Error Step -->
      <div v-if="step === 'error'" class="text-center py-6">
        <div class="size-16 mx-auto mb-4 rounded-full bg-red-100 dark:bg-red-900/30 flex items-center justify-center">
          <span class="material-symbols-outlined text-3xl text-red-600">error</span>
        </div>
        <h3 class="text-lg font-semibold mb-2">Connection Failed</h3>
        <p class="text-sm text-red-600 mb-4">{{ error }}</p>
        <div class="flex gap-2">
          <Button variant="secondary" full-width @click="startOAuthFlow">
            Try Again
          </Button>
          <Button variant="ghost" full-width @click="handleClose">
            Cancel
          </Button>
        </div>
      </div>
    </div>
  </Modal>
</template>
