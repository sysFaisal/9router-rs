<!-- ponytail: port 1:1 dari 9router providers/components/WebLoginButton.js. Start/cancel/poll asal memanggil API web-login -> lokal no-op visual (tidak ada fetch/polling, tidak ada cookie disimpan, tidak ada sukses palsu); modal profil tetap bisa dibuka/dipilih lokal. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Modal from "@/shared/components/Modal.vue";

const props = defineProps({
  providerId: { type: String, required: true },
  onConnected: { type: Function, default: undefined },
  size: { type: String, default: "sm" },
});
void props.onConnected;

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
const profiles = ref(["default"]);
const profile = ref("default");

const busy = computed(() => phase.value === "opening" || phase.value === "waiting");

function handleClose() {
  if (busy.value) return;
  open.value = false;
  if (phase.value === "error") {
    phase.value = "idle";
    message.value = "";
  }
}
function pickProfile(value) {
  profile.value = value;
}
function handleNewProfile() {
  const name = window.prompt("New browser profile name (e.g. work, personal):", "");
  if (!name) return;
  const cleaned = name.trim().replace(/[^a-zA-Z0-9_-]/g, "-").slice(0, 40);
  if (!cleaned) return;
  if (!profiles.value.includes(cleaned)) profiles.value = [...profiles.value, cleaned];
  pickProfile(cleaned);
}
// ponytail: start/cancel/poll API asal dibuat no-op visual; tidak ada fetch, tidak ada polling.
function noop() {}
</script>

<template>
  <Button
    :size="size"
    icon="language"
    variant="secondary"
    title="Open a browser window, log in by hand — the cookie is captured automatically"
    @click="phase = 'idle'; message = ''; open = true"
  >
    Login via Browser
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
            :class="`flex items-center gap-2 text-sm ${index < (phase === 'opening' ? 0 : 1) ? 'text-green-600 dark:text-green-400' : phase === 'opening' ? (index === 0 ? 'text-primary' : 'text-text-muted opacity-50') : index === 1 ? 'text-primary' : 'text-text-muted opacity-50'}`"
          >
            <span :class="`material-symbols-outlined text-[18px] ${index === (phase === 'opening' ? 0 : 1) ? 'animate-pulse' : ''}`">
              {{ index < (phase === "opening" ? 0 : 1) ? "check_circle" : stage.icon }}
            </span>
            {{ stage.label }}
          </li>
          <li v-if="message" class="pl-6 text-xs text-text-muted">{{ message }}</li>
        </ol>
      </div>

      <div class="flex gap-2">
        <template v-if="phase === 'success'">
          <Button full-width @click="handleClose">Done</Button>
        </template>
        <template v-else-if="busy">
          <!-- ponytail: Cancel asal memanggil API web-login; static preview -> no-op lokal. -->
          <Button variant="ghost" full-width @click="noop">Cancel</Button>
        </template>
        <template v-else>
          <!-- ponytail: Open Browser & Login asal membuka browser + polling API; static preview -> disabled no-op. -->
          <Button full-width disabled @click="noop">
            Open Browser &amp; Login
          </Button>
          <Button variant="ghost" full-width :disabled="busy" @click="handleClose">Close</Button>
        </template>
      </div>
    </div>
  </Modal>
</template>
