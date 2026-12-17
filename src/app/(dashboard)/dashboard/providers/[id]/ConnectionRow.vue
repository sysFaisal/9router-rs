<!-- ponytail: port 1:1 dari 9router providers/[id]/ConnectionRow.js. Tooltip shared belum terport Vue -> render lokal setara di file ini (portal + fixed, penunjuk komponen asal Tooltip). onUpdateProxy/onEdit/onDelete/test action: callback parent (API nyata di caller); baris ini hanya emit event. -->
<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Badge from "@/shared/components/Badge.vue";
import Toggle from "@/shared/components/Toggle.vue";
import CooldownTimer from "./CooldownTimer.vue";

const props = defineProps({
  connection: { type: Object, required: true },
  proxyPools: { type: Array, default: () => [] },
  isOAuth: { type: Boolean, required: true },
  isFirst: { type: Boolean, required: true },
  isLast: { type: Boolean, required: true },
  onMoveUp: { type: Function, required: true },
  onMoveDown: { type: Function, required: true },
  onToggleActive: { type: Function, required: true },
  onUpdateProxy: { type: Function, default: undefined },
  onEdit: { type: Function, required: true },
  onDelete: { type: Function, required: true },
  oneByOneStatus: { type: Object, default: null },
  autoPing: { type: Object, default: null },
});

const showProxyDropdown = ref(false);
const updatingProxy = ref(false);
const isCooldown = ref(false);
const proxyDropdownRef = ref(null);
const proxyBtnRef = ref(null);
const proxyDropdownStyle = ref(null);
const tooltipRef = ref(null);
const tooltipStyle = ref(null);
let tooltipTimer = null;

const proxyPoolMap = computed(() => new Map((props.proxyPools || []).map((pool) => [pool.id, pool])));
const boundProxyPoolId = computed(() => props.connection.providerSpecificData?.proxyPoolId || null);
const boundProxyPool = computed(() => (boundProxyPoolId.value ? proxyPoolMap.value.get(boundProxyPoolId.value) : null));
const hasLegacyProxy = computed(
  () => props.connection.providerSpecificData?.connectionProxyEnabled === true && !!props.connection.providerSpecificData?.connectionProxyUrl,
);
const hasAnyProxy = computed(() => !!boundProxyPoolId.value || hasLegacyProxy.value);
const proxyDisplayText = computed(() =>
  boundProxyPool.value
    ? `Pool: ${boundProxyPool.value.name}`
    : boundProxyPoolId.value
      ? `Pool: ${boundProxyPoolId.value} (inactive/missing)`
      : hasLegacyProxy.value
        ? `Legacy: ${props.connection.providerSpecificData?.connectionProxyUrl}`
        : "",
);
const maskedProxyUrl = computed(() => {
  const raw = boundProxyPool.value?.proxyUrl || props.connection.providerSpecificData?.connectionProxyUrl;
  if (!raw) return "";
  try {
    const p = new URL(raw);
    return `${p.protocol}//${p.hostname}${p.port ? `:${p.port}` : ""}`;
  } catch {
    return raw;
  }
});
const noProxyText = computed(() => boundProxyPool.value?.noProxy || props.connection.providerSpecificData?.connectionNoProxy || "");
const proxyBadgeVariant = computed(() => {
  if (boundProxyPool.value?.isActive === true) return "success";
  if (boundProxyPoolId.value || hasLegacyProxy.value) return "error";
  return "default";
});
const modelLockUntil = computed(
  () =>
    Object.entries(props.connection)
      .filter(([k]) => k.startsWith("modelLock_"))
      .map(([, v]) => v)
      .filter(Boolean)
      .sort()[0] || null,
);

function checkCooldown() {
  const until = Object.entries(props.connection)
    .filter(([k]) => k.startsWith("modelLock_"))
    .map(([, v]) => v)
    .filter((v) => v && new Date(v).getTime() > Date.now())
    .sort()[0] || null;
  isCooldown.value = !!until;
}

let cooldownTimer = null;
watch(modelLockUntil, (until) => {
  if (cooldownTimer) clearInterval(cooldownTimer);
  checkCooldown();
  cooldownTimer = until ? setInterval(checkCooldown, 1000) : null;
});

function closeProxyDropdown() { showProxyDropdown.value = false; }
onMounted(() => {
  checkCooldown();
  if (modelLockUntil.value) cooldownTimer = setInterval(checkCooldown, 1000);
  // Listener dropdown proxy dipasang sekali di sini (Vue watch mengabaikan
  // return value — idiom cleanup useEffect React tidak berlaku di sini).
  document.addEventListener("mousedown", onDocMouseDown);
  window.addEventListener("resize", closeProxyDropdown);
  document.addEventListener("scroll", closeProxyDropdown, true);
});
onBeforeUnmount(() => {
  if (cooldownTimer) clearInterval(cooldownTimer);
  if (tooltipTimer) clearTimeout(tooltipTimer);
  // Vue watch mengabaikan return value — cleanup fn useEffect React tidak
  // jalan. Lepas listener dropdown sekali di sini.
  document.removeEventListener("mousedown", onDocMouseDown);
  window.removeEventListener("resize", closeProxyDropdown);
  document.removeEventListener("scroll", closeProxyDropdown, true);
});

function onDocMouseDown(e) {
  if (proxyDropdownRef.value?.contains(e.target) || proxyBtnRef.value?.contains(e.target)) return;
  showProxyDropdown.value = false;
}

function toggleProxyDropdown() {
  if (showProxyDropdown.value) { showProxyDropdown.value = false; return; }
  const rect = proxyBtnRef.value?.getBoundingClientRect();
  if (!rect) { showProxyDropdown.value = true; return; }
  const estimatedHeight = ((props.proxyPools?.length || 0) + 1) * 34 + 8;
  const spaceBelow = window.innerHeight - rect.bottom;
  const flipUp = spaceBelow < estimatedHeight && rect.top > spaceBelow;
  proxyDropdownStyle.value = {
    position: "fixed",
    right: `${window.innerWidth - rect.right}px`,
    ...(flipUp
      ? { bottom: `${window.innerHeight - rect.top + 4}px`, maxHeight: `${Math.max(rect.top - 8, 120)}px` }
      : { top: `${rect.bottom + 4}px`, maxHeight: `${Math.max(spaceBelow - 8, 120)}px` }),
  };
  showProxyDropdown.value = true;
}

// ponytail: Tooltip shared belum terport Vue — render lokal setara komponen asal Tooltip di file ini.
function showTooltip() {
  const rect = tooltipRef.value?.getBoundingClientRect();
  if (!rect) return;
  const midX = rect.left + rect.width / 2;
  tooltipStyle.value = {
    position: "fixed",
    bottom: `${window.innerHeight - rect.top + 6}px`,
    left: `${midX}px`,
    transform: "translateX(-50%)",
  };
}
function scheduleTooltip() {
  if (tooltipTimer) clearTimeout(tooltipTimer);
  tooltipTimer = setTimeout(showTooltip, 500);
}
function hideTooltip() {
  if (tooltipTimer) clearTimeout(tooltipTimer);
  tooltipStyle.value = null;
}

const effectiveStatus = computed(() =>
  props.connection.testStatus === "unavailable" && !isCooldown.value ? "active" : props.connection.testStatus,
);

function getStatusVariant() {
  if (props.connection.isActive === false) return "default";
  if (effectiveStatus.value === "active" || effectiveStatus.value === "success") return "success";
  if (effectiveStatus.value === "error" || effectiveStatus.value === "expired" || effectiveStatus.value === "unavailable") return "error";
  return "default";
}

const rowAuthType = computed(() => props.connection.authType || (props.isOAuth ? "oauth" : "apikey"));
const isOAuthConnection = computed(() => rowAuthType.value === "oauth");
const isCookieConnection = computed(() => rowAuthType.value === "cookie");
const isLeaseConnection = computed(() => rowAuthType.value === "mcode-lease");
const authIcon = computed(() =>
  isLeaseConnection.value ? "desktop_windows" : isCookieConnection.value ? "cookie" : isOAuthConnection.value ? "lock" : "key",
);
const authLabel = computed(() =>
  isLeaseConnection.value ? "Desktop Lease" : isOAuthConnection.value ? "OAuth" : isCookieConnection.value ? "Cookie" : "API Key",
);
const displayName = computed(
  () =>
    props.connection.name?.trim() ||
    props.connection.email?.trim() ||
    props.connection.displayName?.trim() ||
    (isLeaseConnection.value ? "Desktop Lease" : isOAuthConnection.value ? "OAuth Account" : isCookieConnection.value ? "Cookie Account" : "API Key"),
);
const secondaryDisplayName = computed(() => {
  const n = props.connection.name?.trim();
  const e = props.connection.email?.trim();
  const d = props.connection.displayName?.trim();
  if (n && e && n !== e) return e;
  if (n && d && n !== d) return d;
  return null;
});

const autoPingTooltip = computed(() => {
  if (!props.autoPing) return "";
  const activeModes = [];
  if (props.autoPing.reactiveOn) activeModes.push("On reset");
  if (props.autoPing.scheduleOn) activeModes.push(`Scheduled (${props.autoPing.scheduleSummary || "active"})`);
  if (activeModes.length > 0) return `Auto-ping active: ${activeModes.join(" + ")}. Click to configure.`;
  return props.autoPing.provider === "codex"
    ? "Auto-starts the next 5h Codex window after reset or on schedule. Click to configure."
    : "Auto-starts a new window on quota reset or fixed schedule. Click to configure.";
});

const oneByOneVariant = computed(() => {
  if (!props.oneByOneStatus) return "default";
  if (props.oneByOneStatus.state === "success") return "success";
  if (props.oneByOneStatus.state === "failed") return "error";
  if (props.oneByOneStatus.state === "testing") return "primary";
  return "default";
});
const oneByOneLabel = computed(() => {
  if (!props.oneByOneStatus) return null;
  if (props.oneByOneStatus.state === "queued") return "queued";
  if (props.oneByOneStatus.state === "testing") return "testing";
  if (props.oneByOneStatus.state === "success") return "success";
  if (props.oneByOneStatus.state === "failed") return props.oneByOneStatus.error ? `failed: ${props.oneByOneStatus.error}` : "failed";
  return null;
});

const actionCount = computed(() => 2 + ((props.proxyPools || []).length > 0 ? 1 : 0) + (props.autoPing ? 1 : 0));

async function handleSelectProxy(poolId) {
  updatingProxy.value = true;
  try {
    // ponytail: proxy update diteruskan ke callback parent yang memanggil API.
    props.onUpdateProxy?.(poolId === "__none__" ? null : poolId);
  } finally {
    updatingProxy.value = false;
    showProxyDropdown.value = false;
  }
}
</script>

<template>
  <div :class="`group relative flex min-w-0 flex-col gap-3 rounded-lg p-2 transition-colors hover:bg-black/[0.02] dark:hover:bg-white/[0.02] sm:flex-row sm:items-center sm:justify-between ${connection.isActive === false ? 'opacity-60' : ''}`">
    <div class="flex min-w-0 flex-1 items-start gap-2 pr-12 sm:items-center sm:gap-3 sm:pr-0">
      <div class="flex shrink-0 flex-col">
        <button
          type="button"
          :disabled="isFirst"
          :class="`p-0.5 rounded ${isFirst ? 'text-text-muted/30 cursor-not-allowed' : 'hover:bg-sidebar text-text-muted hover:text-primary'}`"
          @click="onMoveUp"
        >
          <span class="material-symbols-outlined text-sm">keyboard_arrow_up</span>
        </button>
        <button
          type="button"
          :disabled="isLast"
          :class="`p-0.5 rounded ${isLast ? 'text-text-muted/30 cursor-not-allowed' : 'hover:bg-sidebar text-text-muted hover:text-primary'}`"
          @click="onMoveDown"
        >
          <span class="material-symbols-outlined text-sm">keyboard_arrow_down</span>
        </button>
      </div>
      <span class="material-symbols-outlined shrink-0 text-base text-text-muted">{{ authIcon }}</span>
      <div class="flex-1 min-w-0">
        <p class="text-sm font-medium truncate">{{ displayName }}</p>
        <p v-if="secondaryDisplayName" class="text-xs text-text-muted truncate">{{ secondaryDisplayName }}</p>
        <div class="mt-1 flex min-w-0 flex-wrap items-center gap-1.5 sm:gap-2">
          <Badge :variant="getStatusVariant()" size="sm" dot>
            {{ connection.isActive === false ? "disabled" : effectiveStatus || "Unknown" }}
          </Badge>
          <Badge variant="default" size="sm">{{ authLabel }}</Badge>
          <Badge v-if="hasAnyProxy" :variant="proxyBadgeVariant" size="sm">Proxy</Badge>
          <CooldownTimer v-if="isCooldown && connection.isActive !== false" :until="modelLockUntil" />
          <span
            v-if="connection.lastError && connection.isActive !== false"
            class="max-w-full truncate text-xs text-red-500 sm:max-w-[300px]"
            :title="connection.lastError"
          >{{ connection.lastError }}</span>
          <span class="text-xs text-text-muted">#{{ connection.priority }}</span>
          <span v-if="connection.globalPriority" class="text-xs text-text-muted">Auto: {{ connection.globalPriority }}</span>
          <Badge v-if="oneByOneLabel" :variant="oneByOneVariant" size="sm">{{ oneByOneLabel }}</Badge>
        </div>
        <div v-if="hasAnyProxy" class="mt-1 flex items-center gap-2 flex-wrap">
          <span class="max-w-full truncate text-[11px] text-text-muted sm:max-w-[420px]" :title="proxyDisplayText">{{ proxyDisplayText }}</span>
          <code v-if="maskedProxyUrl" class="max-w-full truncate rounded bg-black/5 px-1 py-0.5 font-mono text-[10px] text-text-muted dark:bg-white/5 sm:max-w-[260px]">{{ maskedProxyUrl }}</code>
          <span v-if="noProxyText" class="max-w-full truncate text-[11px] text-text-muted sm:max-w-[320px]" :title="noProxyText">no_proxy: {{ noProxyText }}</span>
        </div>
      </div>
    </div>
    <div class="flex w-full items-center gap-2 sm:w-auto sm:justify-end">
      <div :class="`grid flex-1 gap-1 sm:flex sm:flex-none ${actionCount === 4 ? 'grid-cols-4' : actionCount === 3 ? 'grid-cols-3' : 'grid-cols-2'}`">
        <div v-if="(proxyPools || []).length > 0">
          <button
            ref="proxyBtnRef"
            type="button"
            :aria-expanded="showProxyDropdown"
            aria-haspopup="menu"
            aria-controls="row-proxy-menu"
            :class="`flex w-full flex-col items-center rounded px-1.5 py-1 transition-colors hover:bg-black/5 dark:hover:bg-white/5 ${hasAnyProxy ? 'text-primary' : 'text-text-muted hover:text-primary'}`"
            :disabled="updatingProxy"
            @click="toggleProxyDropdown"
          >
            <span class="material-symbols-outlined text-[18px]">{{ updatingProxy ? "progress_activity" : "lan" }}</span>
            <span class="text-[10px] leading-tight whitespace-nowrap">Proxy</span>
          </button>
          <Teleport to="body">
            <div
              v-if="showProxyDropdown"
              ref="proxyDropdownRef"
              :style="proxyDropdownStyle"
              id="row-proxy-menu"
              role="menu"
              class="z-50 max-w-[78vw] min-w-[160px] overflow-y-auto rounded-[16px] lg-menu p-1.5"
            >
              <button
                type="button"
                role="menuitem"
                :class="`w-full text-left px-3 py-1.5 text-sm hover:bg-black/5 dark:hover:bg-white/5 ${!boundProxyPoolId ? 'text-primary font-medium' : 'text-text-main'}`"
                @click="handleSelectProxy('__none__')"
              >None</button>
              <button
                v-for="pool in proxyPools"
                :key="pool.id"
                type="button"
                role="menuitem"
                :class="`w-full text-left px-3 py-1.5 text-sm hover:bg-black/5 dark:hover:bg-white/5 ${boundProxyPoolId === pool.id ? 'text-primary font-medium' : 'text-text-main'}`"
                @click="handleSelectProxy(pool.id)"
              >{{ pool.name }}</button>
            </div>
          </Teleport>
        </div>
        <div
          v-if="autoPing"
          ref="tooltipRef"
          class="relative inline-flex"
          @mouseenter="scheduleTooltip"
          @mouseleave="hideTooltip"
          @focusin="showTooltip"
          @focusout="hideTooltip"
        >
          <button
            type="button"
            :class="`flex w-full flex-col items-center rounded px-1.5 py-1 transition-colors hover:bg-black/5 dark:hover:bg-white/5 ${autoPing.isActive ? 'text-primary' : 'text-text-muted hover:text-primary'}`"
            @click="autoPing.onConfigure"
          >
            <span class="material-symbols-outlined text-[18px]">bolt</span>
            <span class="text-[10px] leading-tight whitespace-nowrap">Auto-ping</span>
          </button>
          <Teleport to="body">
            <div
              v-if="tooltipStyle"
              role="tooltip"
              :style="tooltipStyle"
              class="pointer-events-none z-50 w-max max-w-56 rounded-[10px] border border-white/15 px-2.5 py-1.5 text-[11px] leading-snug text-white whitespace-normal backdrop-blur-xl shadow-[0_10px_30px_-10px_rgba(0,0,0,0.55)] lg-materialize bg-neutral-900/85"
            >
              {{ autoPingTooltip }}
            </div>
          </Teleport>
        </div>
        <button type="button" class="flex flex-col items-center rounded px-1.5 py-1 text-text-muted hover:bg-black/5 hover:text-primary dark:hover:bg-white/5" @click="onEdit">
          <span class="material-symbols-outlined text-[18px]">edit</span>
          <span class="text-[10px] leading-tight whitespace-nowrap">Edit</span>
        </button>
        <button type="button" class="flex flex-col items-center rounded px-1.5 py-1 text-red-500 hover:bg-red-500/10" @click="onDelete">
          <span class="material-symbols-outlined text-[18px]">delete</span>
          <span class="text-[10px] leading-tight whitespace-nowrap">Delete</span>
        </button>
      </div>
      <Toggle
        size="sm"
        :checked="connection.isActive ?? true"
        :title="(connection.isActive ?? true) ? 'Disable connection' : 'Enable connection'"
        class-name="absolute right-2 top-3 sm:static"
        @change="onToggleActive"
      />
    </div>
  </div>
</template>
