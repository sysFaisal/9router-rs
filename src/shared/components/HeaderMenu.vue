<!-- ponytail: port 1:1 dari 9router src/shared/components/HeaderMenu.js. Shutdown POST /api/version/shutdown (upstream; tidak ada fallback /api/shutdown). Change Log: HeaderMenu fetch GITHUB_CONFIG.changelogUrl + konversi markdown->html lalu render ChangelogModal langsung; slot changelog pemanggil (Header.vue) tetap dihormati. -->
<script setup>
import { onBeforeUnmount, ref, watch } from "vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import ChangelogModal from "@/shared/components/ChangelogModal.vue";
import { GITHUB_CONFIG } from "@/shared/constants/config.js";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  onLogout: { type: Function, default: undefined },
});

const emit = defineEmits(["logout"]);

const isOpen = ref(false);
const shutdownOpen = ref(false);
const isShuttingDown = ref(false);
const changelogOpen = ref(false);
const changelogHtml = ref("");
const changelogLoading = ref(false);
const changelogError = ref("");
const menuRef = ref(null);
const menuPanelRef = ref(null);
const triggerRef = ref(null);
let rafId = null;
let clickOutsideHandler = null;
let escapeHandler = null;

function close() {
  isOpen.value = false;
}

watch(isOpen, (open) => {
  if (clickOutsideHandler) document.removeEventListener("mousedown", clickOutsideHandler);
  if (escapeHandler) document.removeEventListener("keydown", escapeHandler);
  clickOutsideHandler = null;
  escapeHandler = null;
  if (rafId !== null) cancelAnimationFrame(rafId);
  rafId = null;
  if (!open) return;

  clickOutsideHandler = (e) => {
    if (menuRef.value && !menuRef.value.contains(e.target)) isOpen.value = false;
  };
  document.addEventListener("mousedown", clickOutsideHandler);
  rafId = requestAnimationFrame(() => {
    menuPanelRef.value?.querySelector('[role="menuitem"]')?.focus();
  });
  escapeHandler = (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    isOpen.value = false;
    triggerRef.value?.focus();
  };
  document.addEventListener("keydown", escapeHandler);
});

onBeforeUnmount(() => {
  if (clickOutsideHandler) document.removeEventListener("mousedown", clickOutsideHandler);
  if (escapeHandler) document.removeEventListener("keydown", escapeHandler);
  if (rafId !== null) cancelAnimationFrame(rafId);
});

function handleMenuKeyDown(event) {
  const items = Array.from(menuPanelRef.value?.querySelectorAll('[role="menuitem"]') || []);
  const index = items.indexOf(document.activeElement);
  if (!items.length) return;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    items[(index + 1) % items.length]?.focus();
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    items[(index - 1 + items.length) % items.length]?.focus();
  } else if (event.key === "Home") {
    event.preventDefault();
    items[0]?.focus();
  } else if (event.key === "End") {
    event.preventDefault();
    items[items.length - 1]?.focus();
  } else if (event.key === "Tab") {
    close();
  }
}

async function handleShutdown() {
  isShuttingDown.value = true;
  try {
    await fetch("/api/version/shutdown", { method: "POST" });
  } catch (e) {
    // Expected to fail as server shuts down; ignore error
  }
  isShuttingDown.value = false;
  shutdownOpen.value = false;
}

function escapeHtml(text) {
  return String(text)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

// ponytail: upstream memakai lib `marked` (tidak ada di package.json repo ini dan menambah dep dilarang); konversi markdown->HTML minimal setara untuk CHANGELOG (heading/list/paragraph/link/code) dengan escape dulu, tanpa sanitizer tambahan — lihat laporan.
function markdownToHtml(md) {
  const lines = String(md).split(/\r?\n/);
  const out = [];
  let inList = false;
  let inCode = false;
  const closeList = () => { if (inList) { out.push("</ul>"); inList = false; } };
  const inline = (t) =>
    escapeHtml(t)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/\*([^*]+)\*/g, "<em>$1</em>")
      .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_m, label, url) =>
        /^(https?:\/\/|mailto:)/i.test(url)
          ? `<a href="${url}" target="_blank" rel="noopener noreferrer">${label}</a>`
          : label
      );
  for (const raw of lines) {
    const line = raw.replace(/\s+$/, "");
    if (/^```/.test(line)) { closeList(); out.push(inCode ? "</code></pre>" : "<pre><code>"); inCode = !inCode; continue; }
    if (inCode) { out.push(escapeHtml(line)); continue; }
    const heading = line.match(/^(#{1,6})\s+(.*)$/);
    if (heading) { closeList(); const level = heading[1].length; out.push(`<h${level}>${inline(heading[2])}</h${level}>`); continue; }
    const item = line.match(/^\s*[-*+]\s+(.*)$/);
    if (item) { if (!inList) { out.push("<ul>"); inList = true; } out.push(`<li>${inline(item[1])}</li>`); continue; }
    closeList();
    if (line.trim()) out.push(`<p>${inline(line)}</p>`);
  }
  closeList();
  if (inCode) out.push("</code></pre>");
  return out.join("\n");
}

async function openChangelog() {
  close();
  changelogOpen.value = true;
  if (changelogHtml.value || changelogLoading.value) return;
  changelogLoading.value = true;
  changelogError.value = "";
  try {
    const res = await fetch(GITHUB_CONFIG.changelogUrl);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const md = await res.text();
    changelogHtml.value = markdownToHtml(md);
  } catch (err) {
    changelogError.value = err?.message || "Failed to load";
  } finally {
    changelogLoading.value = false;
  }
}

function handleLogout() {
  close();
  if (props.onLogout) props.onLogout();
  emit("logout");
}

const menuItemClass = (danger) =>
  cn(
    "flex items-center gap-3 w-full px-3.5 py-1.5 text-[13px] rounded-[10px] transition-colors",
    danger ? "text-red-700 dark:text-red-400 hover:bg-red-500/10" : "text-text-main hover:bg-white/50 dark:hover:bg-white/8",
  );
</script>

<template>
  <div class="relative" ref="menuRef">
    <button
      ref="triggerRef"
      type="button"
      class="flex size-8 items-center justify-center rounded-full text-text-muted hover:text-text-main hover:bg-white/45 dark:hover:bg-white/8 transition-all"
      title="Menu"
      :aria-label="isOpen ? 'Close menu' : 'Open menu'"
      aria-haspopup="menu"
      :aria-expanded="isOpen"
      aria-controls="app-menu"
      @click="isOpen = !isOpen"
    >
      <span aria-hidden="true" class="material-symbols-outlined" style="font-size: 18px">grid_view</span>
    </button>

    <div
      v-if="isOpen"
      ref="menuPanelRef"
      id="app-menu"
      class="absolute right-0 top-full mt-2 w-60 lg-menu rounded-[16px] z-50 lg-materialize origin-top-right overflow-hidden p-1.5"
      role="menu"
      aria-label="App menu"
      @keydown="handleMenuKeyDown"
    >
      <!-- ponytail: slot changelog pemanggil tetap dihormati bila ada; tanpa slot, item ini memuat+merender changelog sendiri (upstream HeaderMenu). Header.vue saat ini mengisi slot dengan modal kosong — lihat laporan. -->
      <slot v-if="$slots.changelog" name="changelog" :close="close" />
      <button
        v-else
        type="button"
        role="menuitem"
        :class="menuItemClass(false)"
        @click="openChangelog"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px] text-text-muted">history</span>
        <span class="flex-1 text-left">Change Log</span>
      </button>

      <div role="separator" class="my-1 h-px bg-border-subtle" />

      <button
        type="button"
        role="menuitem"
        :class="menuItemClass(true)"
        @click="close(); shutdownOpen = true"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">power_settings_new</span>
        <span class="flex-1 text-left">Shutdown</span>
      </button>

      <button
        type="button"
        role="menuitem"
        :class="menuItemClass(true)"
        @click="handleLogout"
      >
        <span aria-hidden="true" class="material-symbols-outlined text-[18px]">logout</span>
        <span class="flex-1 text-left">Logout</span>
      </button>
    </div>
  </div>

  <ChangelogModal
    v-if="!$slots.changelog"
    :is-open="changelogOpen"
    :html="changelogHtml"
    :loading="changelogLoading"
    :error="changelogError"
    @close="changelogOpen = false"
    @update:is-open="changelogOpen = $event"
  />

  <ConfirmModal
    :is-open="shutdownOpen"
    title="Close Proxy"
    message="Are you sure you want to close the proxy server?"
    confirm-text="Close"
    cancel-text="Cancel"
    variant="danger"
    :loading="isShuttingDown"
    @update:is-open="shutdownOpen = $event"
    @close="shutdownOpen = false"
    @confirm="handleShutdown"
  />
</template>
