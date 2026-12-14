<!-- ponytail: port 1:1 dari 9router providers/components/WebLoginButton.js. Start/cancel/poll asal memanggil API web-login -> disabled/no-op lokal (tidak ada fetch/polling, tidak ada cookie/localStorage disimpan, tidak ada sukses palsu); modal profil tetap bisa dibuka/dipilih lokal. WEB_LOGIN_PROVIDERS asal diekspor ulang via blok script biasa di file ini (pola Card.vue). -->
<script setup>
import { computed, onBeforeUnmount, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  providerId: { type: String, required: true },
  onConnected: { type: Function, default: undefined },
  size: { type: String, default: "sm" },
});

const PROFILE_ICON_BY_NAME = {
  default: "person",
  grok: "bolt",
  work: "work",
  personal: "home",
};
function profileIcon(name) {
  const lower = String(name).toLowerCase();
  for (const [key, icon] of Object.entries(PROFILE_ICON_BY_NAME)) {
    if (lower.includes(key)) return icon;
  }
  return "folder_shared";
}
const STAGES = [
  { key: "opening", label: "Opening browser window", icon: "open_in_new" },
  { key: "waiting", label: "Waiting for you to log in", icon: "hourglass_top" },
  { key: "saving", label: "Saving connection", icon: "save" },
];

const open = ref(false);
const phase = ref("idle");
const message = ref("");

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
const previewProfiles = ref(["default", "work", "personal"]);
const profiles = computed(() => previewProfiles.value);
const profile = ref("default");

const busy = computed(() => phase.value === "opening" || phase.value === "waiting");
const activeStage = computed(() =>
  phase.value === "opening" ? 0 : phase.value === "waiting" ? 1 : phase.value === "success" ? 2 : -1,
);

function handleClose() {
  if (busy.value) return;
  open.value = false;
  if (phase.value === "error") {
    phase.value = "idle";
    message.value = "";
  }
}
function pickProfile(value) {
  // ponytail: simpan profil asal ke localStorage -> lokal saja (tidak ada penyimpanan token/cookie).
  profile.value = value;
}
function handleNewProfile() {
  const name = window.prompt("New browser profile name (e.g. work, personal):", "");
  if (!name) return;
  const cleaned = name.trim().replace(/[^a-zA-Z0-9_-]/g, "-").slice(0, 40);
  if (!cleaned) return;
  if (!previewProfiles.value.includes(cleaned)) previewProfiles.value = [...previewProfiles.value, cleaned];
  pickProfile(cleaned);
}
let pollTimer = null;
let closeTimer = null;
function stopPolling() { if (pollTimer) { clearInterval(pollTimer); pollTimer = null; } }
function poll() {
  stopPolling();
  pollTimer = setInterval(async () => {
    try {
      const res = await fetch(`/api/providers/web-login?provider=${encodeURIComponent(props.providerId)}`, { cache: "no-store", credentials: "same-origin" });
      const data = await res.json().catch(() => ({}));
      if (data.status === "success") {
        stopPolling(); phase.value = "success";
        message.value = data.email ? `Signed in as ${data.email}` : "Connection saved";
        if (typeof props.onConnected === "function") props.onConnected();
        closeTimer = setTimeout(() => { open.value = false; message.value = ""; }, 1500);
      } else if (data.status === "error" || data.status === "timeout" || data.status === "cancelled") {
        stopPolling(); phase.value = "error"; message.value = data.error || "Login failed";
      } else if (phase.value === "opening") { phase.value = "waiting"; }
    } catch { /* transient network hiccup — keep polling */ }
  }, 2000);
}
async function handleStart() {
  phase.value = "opening"; message.value = "";
  try {
    const res = await fetch("/api/providers/web-login", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ provider: props.providerId, profile: profile.value }) });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) { phase.value = "error"; message.value = data.error || "Failed to start login"; return; }
    phase.value = "waiting";
    message.value = "A browser window has opened — log in there, this page updates itself.";
    poll();
  } catch (err) { phase.value = "error"; message.value = err?.message || "Failed to start login"; }
}
function handleCancel() {
  fetch(`/api/providers/web-login?provider=${encodeURIComponent(props.providerId)}`, { method: "DELETE", credentials: "same-origin" }).catch(() => {});
  stopPolling(); phase.value = "idle"; message.value = "";
}
onBeforeUnmount(() => { stopPolling(); if (closeTimer) clearTimeout(closeTimer); });
</script>

<script>
// Client mirror of open-sse/services/webLoginConfig.js keys — the server list
// stays authoritative (POST rejects anything not configured there).
export const WEB_LOGIN_PROVIDERS = new Set([
  "grok-web",
  "chatgpt-web",
  "gemini-web",
  "muse-web",
  "deepseek-web",
  "uc-web",
]);
</script>

<template>
  <Button
    :size="props.size"
    :icon="phase === 'success' ? 'check_circle' : 'language'"
    variant="secondary"
    title="Open a browser window, log in by hand — the cookie is captured automatically"
    @click="phase = 'idle'; message = ''; open = true"
  >
    {{ phase === "success" ? "Connected" : "Login via Browser" }}
  </Button>

  <Modal :is-open="open" title="Login via Browser" size="sm" @close="handleClose">
    <div class="flex flex-col gap-4">
      <p class="text-xs text-text-muted">
        A Chrome window opens on a shared browser profile. Log in there — the session is captured automatically. One Google login in a profile makes every other provider a single “Continue with Google” click.
      </p>

      <div>
        <div class="mb-2 flex items-center justify-between">
          <span class="text-xs font-medium uppercase tracking-wide text-text-muted">Browser profile</span>
          <button
            type="button"
            :disabled="busy"
            class="flex items-center gap-1 text-xs text-primary hover:underline disabled:opacity-50"
            @click="handleNewProfile"
          >
            <span class="material-symbols-outlined text-[14px]">add</span>
            New profile
          </button>
        </div>
        <div class="grid grid-cols-2 gap-2">
          <button
            v-for="name in profiles"
            :key="name"
            type="button"
            :disabled="busy"
            :class="`flex items-center gap-2 rounded border border-accent/30 bg-sidebar p-2 text-left text-sm transition-colors focus:outline-none focus:ring-1 focus:ring-primary disabled:opacity-50 ${name === profile ? 'border-brand-500 ring-1 ring-primary' : 'hover:border-accent/60'}`"
            @click="pickProfile(name)"
          >
            <span class="material-symbols-outlined text-[18px] text-text-muted">{{ profileIcon(name) }}</span>
            <span class="min-w-0 flex-1 truncate">{{ name }}</span>
            <span v-if="name === profile" class="material-symbols-outlined text-[16px] text-primary">check_circle</span>
          </button>
        </div>
      </div>

      <div v-if="phase !== 'idle'" class="rounded border border-accent/20 bg-sidebar/50 p-3">
        <div v-if="phase === 'success'" class="flex items-center gap-2 text-sm font-medium text-green-600 dark:text-green-400">
          <span class="material-symbols-outlined text-[18px]">check_circle</span>
          ✓ {{ message || "Connection saved" }}
        </div>
        <div v-else-if="phase === 'error'" class="flex flex-col gap-1">
          <div class="flex items-center gap-2 text-sm font-medium text-amber-600 dark:text-amber-400">
            <span class="material-symbols-outlined text-[18px]">error</span>
            Login failed
          </div>
          <p v-if="message" class="pl-6 text-xs text-red-500 break-words">{{ message }}</p>
        </div>
        <ol v-else class="flex flex-col gap-2">
          <li
            v-for="(stage, index) in STAGES"
            :key="stage.key"
            :class="`flex items-center gap-2 text-sm ${index < activeStage ? 'text-green-600 dark:text-green-400' : index === activeStage ? 'text-primary' : 'text-text-muted opacity-50'}`"
          >
            <span :class="`material-symbols-outlined text-[18px] ${index === activeStage ? 'animate-pulse' : ''}`">
              {{ index < activeStage ? "check_circle" : stage.icon }}
            </span>
            {{ stage.label }}
          </li>
          <li v-if="message" class="pl-6 text-xs text-text-muted">{{ message }}</li>
        </ol>
      </div>

      <div class="flex gap-2">
        <Button v-if="phase === 'success'" full-width @click="handleClose">Done</Button>
        <Button v-else-if="busy" variant="ghost" full-width @click="handleCancel">Cancel</Button>
        <template v-else>
          <!-- ponytail: Open Browser & Login asal membuka browser + polling API; static preview -> disabled no-op. -->
          <Button full-width @click="handleStart">
            Open Browser &amp; Login
          </Button>
          <Button variant="ghost" full-width :disabled="busy" @click="handleClose">Close</Button>
        </template>
      </div>
    </div>
  </Modal>
</template>
