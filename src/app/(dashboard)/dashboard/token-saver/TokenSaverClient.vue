<!-- ponytail: port visual 1:1 dari 9router token-saver/TokenSaverClient.js. Settings dari GET+PATCH nyata /api/settings (backend Rust meng-expose PATCH, bukan PUT); status/aksi proses headroom (GET /api/headroom/status|extras, POST start/stop/restart, POST/DELETE extras) dan pxpipe (GET /api/pxpipe/status|health, POST install/start/stop/restart) kini nyata terdaftar di proxy.rs — error server ditampilkan (revert lokal / pesan error), tanpa toast sukses palsu. JSX `false &&` PXPIPE asal (hidden dari UI) dipertahankan sebagai v-if="false"; modal PXPIPE asal isOpen=false juga dipertahankan sebagai :is-open="false" agar visual 1:1. -->
<!-- ponytail: blok Compression extras (v-if headroomStatus.installed) kini tampil bila status nyata installed=true dari API; bila gagal fetch status kosong (installed=false). -->
<!-- ponytail: tombol Copy memakai hook useCopyToClipboard yang sudah terport; bukan fetch/API. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import Toggle from "@/shared/components/Toggle.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import { useCopyToClipboard } from "@/shared/hooks/useCopyToClipboard.js";

// ponytail: nilai awal kosong jujur; diisi GET /api/settings nyata (PATCH untuk simpan). Tidak ada fallback karangan bila fetch gagal (error ditampilkan).
const emptySettings = {
  rtkEnabled: false,
  headroomEnabled: false,
  headroomUrl: "",
  headroomTimeoutMs: 3000,
  headroomCodeAware: false,
  headroomKompress: false,
  cavemanEnabled: false,
  cavemanLevel: "full",
  ponytailEnabled: false,
  ponytailLevel: "full",
  customPromptEnabled: false,
  customPrompt: "",
  reaAllowEnabled: false,
  pxpipeEnabled: false,
  pxpipeMinChars: 25000,
};
// ponytail: level caveman/ponytail adalah enum UI tetap (tidak ada endpoint katalognya); daftar ini kontrak tampilan, bukan data sesi.
const CAVEMAN_LEVELS = [
  { id: "lite", label: "Lite", desc: "Drop filler, keep grammar" },
  { id: "full", label: "Full", desc: "Drop articles, fragments OK" },
  { id: "ultra", label: "Ultra", desc: "Telegraphic, max compression" },
];
const PONYTAIL_LEVELS = [
  { id: "lite", label: "Lite", desc: "Build asked, name lazier option" },
  { id: "full", label: "Full", desc: "Ladder enforced: stdlib/native first" },
  { id: "ultra", label: "Ultra", desc: "YAGNI extremist, deletion first" },
];
// ponytail: status/extras headroom hanya dari GET /api/headroom/status|extras nyata; kosong sampai fetch selesai.
const emptyHeadroomStatus = {
  installed: false,
  running: false,
  python: null,
  loading: false,
  localUrl: true,
  canStart: false,
  managedPid: null,
};
const emptyHeadroomExtras = {
  version: null,
  extras: { code: false, ml: false },
  available: [],
  loading: false,
};
const settingsError = ref("");

const rtkEnabled = ref(emptySettings.rtkEnabled);
const headroomEnabled = ref(emptySettings.headroomEnabled);
const headroomUrl = ref(emptySettings.headroomUrl);
const headroomTimeoutMs = ref(emptySettings.headroomTimeoutMs);
const headroomStatus = ref(emptyHeadroomStatus);
const showHeadroomInstallModal = ref(false);
// ponytail: aksi headroom start/stop nyata memanggil POST /api/headroom/start|stop (terdaftar di proxy.rs).
const headroomActionLoading = ref(false);
const headroomActionError = ref("");
const headroomExtras = ref(emptyHeadroomExtras);
const pendingExtras = ref([]);
const extrasActionLoading = ref(false);
const extrasActionError = ref("");
const removingExtra = ref(null);
const installLog = ref("");
const extrasConfirm = ref(null);
const codeAware = ref(emptySettings.headroomCodeAware);
const kompress = ref(emptySettings.headroomKompress);
const restartingProxy = ref(false);
const cavemanEnabled = ref(emptySettings.cavemanEnabled);
const cavemanLevel = ref(emptySettings.cavemanLevel);
const ponytailEnabled = ref(emptySettings.ponytailEnabled);
const ponytailLevel = ref(emptySettings.ponytailLevel);
const customPromptEnabled = ref(emptySettings.customPromptEnabled);
const customPrompt = ref(emptySettings.customPrompt);
const reaAllowEnabled = ref(emptySettings.reaAllowEnabled);
const pxpipeEnabled = ref(emptySettings.pxpipeEnabled);
const pxpipeMinChars = ref(emptySettings.pxpipeMinChars);
const pxpipeStatus = ref({
  installed: false,
  installing: false,
  running: false,
  version: null,
  loading: false,
});
const pxpipeHealth = ref(null);
const showPxpipeModal = ref(false);
const pxpipeActionLoading = ref(false);
const pxpipeActionError = ref("");

const { copied, copy } = useCopyToClipboard();
const pipInstallCmd = 'pip install "headroom-ai[proxy]"';

// ponytail: settings nyata dari GET /api/settings; backend Rust expose PATCH (bukan PUT seperti Leptos put_json) — revert lokal bila gagal, tanpa toast sukses palsu.
async function patchSettings(body) {
  const res = await fetch("/api/settings", {
    method: "PATCH",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`settings ${res.status}`);
}

function putRevert(field, value, revert) {
  patchSettings({ [field]: value }).catch(() => revert());
}

function boolOr(v, key, fallback) { return typeof v?.[key] === "boolean" ? v[key] : fallback; }
function strOr(v, key, fallback) {
  const x = v?.[key];
  return typeof x === "string" || typeof x === "number" ? String(x) : fallback;
}

onMounted(async () => {
  try {
    const res = await fetch("/api/settings", { credentials: "same-origin" });
    const v = await res.json().catch(() => null);
    if (!res.ok) throw new Error(v?.error ? String(v.error) : `HTTP ${res.status}`);
    if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error("Invalid settings response");
    rtkEnabled.value = boolOr(v, "rtkEnabled", emptySettings.rtkEnabled);
    headroomEnabled.value = boolOr(v, "headroomEnabled", emptySettings.headroomEnabled);
    headroomUrl.value = strOr(v, "headroomUrl", emptySettings.headroomUrl);
    headroomTimeoutMs.value = strOr(v, "headroomTimeoutMs", String(emptySettings.headroomTimeoutMs));
    codeAware.value = boolOr(v, "headroomCompressUserMessages", emptySettings.headroomCodeAware);
    // ponytail: kompress tidak punya field settings yang terbaca; tetap nilai lokal saat ini.
    cavemanEnabled.value = boolOr(v, "cavemanEnabled", emptySettings.cavemanEnabled);
    cavemanLevel.value = strOr(v, "cavemanLevel", emptySettings.cavemanLevel);
    ponytailEnabled.value = boolOr(v, "ponytailEnabled", emptySettings.ponytailEnabled);
    ponytailLevel.value = strOr(v, "ponytailLevel", emptySettings.ponytailLevel);
    customPromptEnabled.value = boolOr(v, "customPromptEnabled", emptySettings.customPromptEnabled);
    customPrompt.value = strOr(v, "customPrompt", emptySettings.customPrompt);
    reaAllowEnabled.value = boolOr(v, "reaAllowEnabled", emptySettings.reaAllowEnabled);
    pxpipeEnabled.value = boolOr(v, "pxpipeEnabled", emptySettings.pxpipeEnabled);
    pxpipeMinChars.value = strOr(v, "pxpipeMinChars", String(emptySettings.pxpipeMinChars));
  } catch (e) { settingsError.value = e?.message || "Failed to load settings"; }
  refreshHeadroomStatus();
  refreshPxpipeStatus();
});

function handleRtkEnabled(value) {
  const prev = rtkEnabled.value;
  rtkEnabled.value = value;
  putRevert("rtkEnabled", value, () => { rtkEnabled.value = prev; });
}
function handleCavemanEnabled(value) {
  const prev = cavemanEnabled.value;
  cavemanEnabled.value = value;
  putRevert("cavemanEnabled", value, () => { cavemanEnabled.value = prev; });
}
function handleCavemanLevel(level) {
  const prev = cavemanLevel.value;
  cavemanLevel.value = level;
  // ponytail: pola Leptos — level hanya dipersist bila saver aktif.
  if (cavemanEnabled.value) putRevert("cavemanLevel", level, () => { cavemanLevel.value = prev; });
}
function handlePonytailEnabled(value) {
  const prev = ponytailEnabled.value;
  ponytailEnabled.value = value;
  putRevert("ponytailEnabled", value, () => { ponytailEnabled.value = prev; });
}
function handlePonytailLevel(level) {
  const prev = ponytailLevel.value;
  ponytailLevel.value = level;
  if (ponytailEnabled.value) putRevert("ponytailLevel", level, () => { ponytailLevel.value = prev; });
}
function handleCustomPromptEnabled(value) {
  const prev = customPromptEnabled.value;
  customPromptEnabled.value = value;
  // ponytail: teks textarea saja tetap lokal; customPrompt ikut PATCH saat toggle berubah (pola Leptos).
  patchSettings({ customPromptEnabled: value, customPrompt: customPrompt.value }).catch(() => { customPromptEnabled.value = prev; });
}
function handleReaAllowEnabled(value) {
  const prev = reaAllowEnabled.value;
  reaAllowEnabled.value = value;
  putRevert("reaAllowEnabled", value, () => { reaAllowEnabled.value = prev; });
}
function handleHeadroomEnabled(value) {
  const prev = headroomEnabled.value;
  const prevUrl = headroomUrl.value;
  headroomUrl.value = headroomUrl.value.trim() || "http://localhost:8787";
  headroomEnabled.value = value;
  putRevert("headroomEnabled", value, () => { headroomEnabled.value = prev; headroomUrl.value = prevUrl; });
}
function handleHeadroomUrlBlur() {
  headroomUrl.value = headroomUrl.value.trim() || "http://localhost:8787";
}
function handleHeadroomTimeoutBlur() {
  const raw = Math.round(Number(headroomTimeoutMs.value));
  headroomTimeoutMs.value = Number.isFinite(raw) && raw > 0 ? raw : 3000;
  putRevert("headroomTimeoutMs", Number(headroomTimeoutMs.value), () => { headroomTimeoutMs.value = 3000; });
}
function handlePxpipeMinCharsBlur() {
  pxpipeMinChars.value = Math.max(0, Number(pxpipeMinChars.value) || 25000);
  putRevert("pxpipeMinChars", Number(pxpipeMinChars.value), () => { pxpipeMinChars.value = 25000; });
}
function serverErrorText(data, fallback) {
  const err = data?.error;
  if (typeof err === "string" && err) return err;
  if (typeof err?.message === "string" && err.message) return err.message;
  return fallback;
}
async function refreshHeadroomStatus() {
  try {
    const res = await fetch("/api/headroom/status", { credentials: "same-origin", cache: "no-store" });
    if (res.ok) {
      const data = await res.json().catch(() => null);
      if (data && typeof data === "object") headroomStatus.value = { ...headroomStatus.value, ...data };
    }
    const exRes = await fetch("/api/headroom/extras", { credentials: "same-origin", cache: "no-store" });
    if (exRes.ok) {
      const ex = await exRes.json().catch(() => null);
      if (ex && typeof ex === "object") headroomExtras.value = { ...headroomExtras.value, ...ex };
    }
  } catch (e) { /* status tetap kosong; error ditampilkan lewat panel aksi */ }
}
async function handleHeadroomStart() {
  headroomActionLoading.value = true; headroomActionError.value = "";
  try {
    const res = await fetch("/api/headroom/start", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) headroomActionError.value = serverErrorText(data, "Failed to start Headroom");
    else refreshHeadroomStatus();
  } catch (e) { headroomActionError.value = e?.message || "Failed to start Headroom"; }
  finally { headroomActionLoading.value = false; }
}
async function handleHeadroomStop() {
  headroomActionLoading.value = true; headroomActionError.value = "";
  try {
    const res = await fetch("/api/headroom/stop", { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) headroomActionError.value = serverErrorText(data, "Failed to stop Headroom");
    else refreshHeadroomStatus();
  } catch (e) { headroomActionError.value = e?.message || "Failed to stop Headroom"; }
  finally { headroomActionLoading.value = false; }
}
async function refreshPxpipeStatus() {
  try {
    const res = await fetch("/api/pxpipe/status", { credentials: "same-origin", cache: "no-store" });
    if (res.ok) {
      const data = await res.json().catch(() => null);
      if (data && typeof data === "object") pxpipeStatus.value = { ...pxpipeStatus.value, ...data };
    }
  } catch (e) { /* status tetap kosong; error ditampilkan lewat panel aksi */ }
  runPxpipeHealth();
}
async function runPxpipeHealth() {
  try {
    const res = await fetch("/api/pxpipe/health", { credentials: "same-origin", cache: "no-store" });
    if (res.ok) pxpipeHealth.value = await res.json().catch(() => null);
  } catch { /* gagal diam */ }
}
async function pxpipeAction(action) {
  pxpipeActionLoading.value = true; pxpipeActionError.value = "";
  try {
    const res = await fetch(`/api/pxpipe/${action}`, { method: "POST", credentials: "same-origin" });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) pxpipeActionError.value = serverErrorText(data, "PXPIPE action failed");
    else refreshPxpipeStatus();
  } catch (e) { pxpipeActionError.value = e?.message || "PXPIPE action failed"; }
  finally { pxpipeActionLoading.value = false; }
}
function togglePendingExtra(extra) {
  pendingExtras.value = pendingExtras.value.includes(extra)
    ? pendingExtras.value.filter((e) => e !== extra)
    : [...pendingExtras.value, extra];
}
function handleInstallExtras() {
  if (pendingExtras.value.length === 0) return;
  if (pendingExtras.value.includes("ml")) {
    extrasConfirm.value = {
      title: "Install [ml]",
      message: "[ml] downloads ~1 GB (torch + huggingface-hub). Continue?",
      confirmText: "Install",
      variant: "primary",
      onConfirm: installExtrasConfirmed,
    };
    return;
  }
  installExtrasConfirmed();
}
async function installExtrasConfirmed() {
  extrasConfirm.value = null;
  extrasActionLoading.value = true; extrasActionError.value = "";
  try {
    const res = await fetch("/api/headroom/extras", {
      method: "POST", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ extras: pendingExtras.value }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) extrasActionError.value = serverErrorText(data, "Failed to install extras");
    else { pendingExtras.value = []; refreshHeadroomStatus(); }
  } catch (e) { extrasActionError.value = e?.message || "Failed to install extras"; }
  finally { extrasActionLoading.value = false; }
}
function handleRemoveExtra(extra) {
  extrasConfirm.value = {
    title: `Remove [${extra}]`,
    message: `Remove [${extra}] and its packages?`,
    confirmText: "Remove",
    variant: "danger",
    onConfirm: () => removeExtraConfirmed(extra),
  };
}
async function removeExtraConfirmed(extra) {
  extrasConfirm.value = null;
  removingExtra.value = extra; extrasActionError.value = "";
  try {
    const res = await fetch("/api/headroom/extras", {
      method: "DELETE", credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ extras: [extra] }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) extrasActionError.value = serverErrorText(data, "Failed to remove extra");
    else refreshHeadroomStatus();
  } catch (e) { extrasActionError.value = e?.message || "Failed to remove extra"; }
  finally { removingExtra.value = null; }
}
function onExtrasConfirm() {
  const fn = extrasConfirm.value?.onConfirm;
  extrasConfirm.value = null;
  fn?.();
}
function toggleExtraActive(extra, value) {
  extrasActionError.value = "";
  if (extra === "code") codeAware.value = value;
  if (extra === "ml") kompress.value = value;
}
function extraTitle(extra) {
  return extra === "code"
    ? "tree-sitter AST compression for code responses"
    : "Kompress-v2 HF model for prose/agentic traces (~+1GB)";
}
function extraActive(extra) {
  return extra === "code" ? codeAware.value : kompress.value;
}

const headroomRunning = computed(() => !!headroomStatus.value.running);
const headroomStatusLabel = computed(() => {
  if (headroomStatus.value.loading) return "Checking…";
  if (headroomRunning.value) return "Running";
  if (headroomStatus.value.localUrl !== false && !headroomStatus.value.installed) return "Not installed";
  if (headroomStatus.value.localUrl !== false) return "Stopped";
  return "External";
});
const headroomLocalUrl = computed(() => headroomStatus.value.localUrl !== false);
const headroomCanStart = computed(() => !!headroomStatus.value.canStart);
const headroomManaged = computed(() => headroomLocalUrl.value && !!headroomStatus.value.managedPid);

const pxpipeHealthy = computed(() => pxpipeHealth.value?.healthy === true);
const pxpipeStatusLabel = computed(() => {
  if (pxpipeStatus.value.loading) return "Checking…";
  if (pxpipeStatus.value.installing) return "Installing…";
  if (!pxpipeStatus.value.installed) return "Not installed";
  if (pxpipeHealthy.value) return "Healthy";
  if (pxpipeStatus.value.running) return "Running";
  return "Stopped";
});
const pxpipeChipClass = computed(() =>
  pxpipeHealthy.value || pxpipeStatus.value.running
    ? "bg-success/15 text-success"
    : "bg-warning/15 text-warning",
);
const cavemanLevelDesc = computed(
  () => CAVEMAN_LEVELS.find((lvl) => lvl.id === cavemanLevel.value)?.desc,
);
const ponytailLevelDesc = computed(
  () => PONYTAIL_LEVELS.find((lvl) => lvl.id === ponytailLevel.value)?.desc,
);
</script>

<template>
  <p v-if="settingsError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ settingsError }}</p>
  <div class="space-y-6 p-6">
    <Card id="rtk">
      <div class="flex items-center justify-between mb-2">
        <h2 class="text-lg font-semibold flex items-center gap-2">
          <span class="material-symbols-outlined text-primary">bolt</span>
          Token Saver
        </h2>
      </div>
      <div class="flex items-center justify-between pt-2 pb-4 border-b border-border gap-4">
        <div class="min-w-0 flex-1">
          <p class="font-medium">
            Compress tool output
            <a
              href="https://github.com/rtk-ai/rtk"
              target="_blank"
              rel="noreferrer"
              class="text-xs font-normal text-primary underline hover:opacity-80"
            >
              (RTK)
            </a>
          </p>
          <p class="text-sm text-text-muted">
            git/grep/ls/tree/logs → 60-90% fewer input tokens
          </p>
        </div>
        <Toggle :checked="rtkEnabled" @change="handleRtkEnabled" />
      </div>
      <div class="flex items-center justify-between py-4 gap-4 flex-wrap">
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-3 flex-wrap">
            <p class="font-medium">
              Compress context
              <a
                href="https://github.com/chopratejas/headroom"
                target="_blank"
                rel="noreferrer"
                class="text-xs font-normal text-primary underline hover:opacity-80"
              >
                (Headroom)
              </a>
            </p>
            <span
              :class="`text-xs px-2 py-0.5 rounded ${headroomRunning ? 'bg-success/15 text-success' : 'bg-warning/15 text-warning'}`"
            >
              {{ headroomStatusLabel }}
            </span>
            <button
              type="button"
              class="text-xs text-primary underline hover:opacity-80"
              @click="showHeadroomInstallModal = true"
            >
              {{ headroomRunning ? "Manage" : "Setup" }}
            </button>
          </div>
          <p class="text-sm text-text-muted mt-1">
            Compress prompts via /v1/compress before routing to the model
          </p>
        </div>
        <Toggle :checked="headroomEnabled" @change="handleHeadroomEnabled" />
      </div>
      <div
        v-if="headroomStatus.installed"
        class="mb-3 ml-1 pl-3 pb-4 border-l-2 border-border"
      >
        <div class="flex items-center gap-2 flex-wrap">
          <span class="text-xs text-text-muted">
            Compression extras{{ headroomExtras.version ? ` · v${headroomExtras.version}` : "" }}:
          </span>
          <template v-for="extra in headroomExtras.available" :key="extra">
            <div
              v-if="headroomExtras.extras[extra]"
              class="flex items-center gap-1.5 text-xs px-2 py-1 rounded border border-success/40 bg-success/5 text-text-main"
              :title="extraTitle(extra)"
            >
              <Toggle
                size="sm"
                :checked="extraActive(extra)"
                :disabled="restartingProxy"
                @change="toggleExtraActive(extra, $event)"
              />
              <span class="font-medium">[{{ extra }}]</span>
              <button
                type="button"
                class="ml-1 text-error underline hover:opacity-80 disabled:opacity-50"
                :disabled="removingExtra === extra"
                :title="`Uninstall [${extra}]`"
                @click="handleRemoveExtra(extra)"
              >
                {{ removingExtra === extra ? "Uninstalling…" : "Uninstall" }}
              </button>
            </div>
            <label
              v-else
              :class="`flex items-center gap-1.5 text-xs px-2 py-1 rounded border cursor-pointer transition-colors ${pendingExtras.includes(extra) ? 'border-primary bg-primary/10 text-primary' : 'border-border text-text-muted hover:bg-surface-2'}`"
              :title="extraTitle(extra)"
            >
              <input
                type="checkbox"
                class="w-3 h-3"
                :checked="pendingExtras.includes(extra)"
                @change="togglePendingExtra(extra)"
              />
              <span class="font-medium">[{{ extra }}]</span>
              <span class="opacity-70">not installed</span>
            </label>
          </template>
          <button
            v-if="pendingExtras.length > 0"
            :disabled="extrasActionLoading"
            class="text-xs px-2.5 py-1 rounded bg-primary text-white hover:opacity-90 disabled:opacity-50"
            @click="handleInstallExtras"
          >
            {{ extrasActionLoading ? "Installing…" : `Install [proxy,${pendingExtras.join(",")}]` }}
          </button>
        </div>
        <p v-if="extrasActionError" class="text-xs text-error mt-1">{{ extrasActionError }}</p>
        <p v-if="restartingProxy" class="text-xs text-text-muted mt-1">Restarting proxy…</p>
        <pre
          v-if="(extrasActionLoading || removingExtra) && installLog"
          class="mt-2 max-h-32 overflow-auto rounded bg-surface-2 p-2 text-[10px] leading-tight text-text-muted whitespace-pre-wrap"
        >{{ installLog }}</pre>
        <p class="text-xs text-text-muted mt-1">
          Installing adds the package; use <code>on</code>/<code>off</code> to activate it (restarts the proxy). Default install is
          <code>[proxy]</code> only (SmartCrusher for JSON). Adding
          <code>[code]</code> enables AST compression
          (Python/JS/TS/Go/Rust/Java/C/C++/Perl). Adding <code>[ml]</code>
          enables the Kompress-v2 HF model for prose/agentic traces but
          adds ~1 GB (torch + huggingface-hub).
        </p>
      </div>
      <div class="flex items-center justify-between pt-4 border-t border-border gap-4 flex-wrap">
        <div class="min-w-0 flex-1">
          <p class="font-medium">
            Compress LLM output
            <a
              href="https://github.com/JuliusBrussee/caveman"
              target="_blank"
              rel="noreferrer"
              class="text-xs font-normal text-primary underline hover:opacity-80"
            >
              (Caveman)
            </a>
          </p>
          <p class="text-sm text-text-muted">
            Terse-style system prompt → ~65% fewer output tokens (up to 87%)
          </p>
        </div>
        <div class="flex items-center gap-3 shrink-0">
          <div v-if="cavemanEnabled" class="flex flex-col items-end gap-1">
            <div class="flex items-center gap-1.5">
              <button
                v-for="lvl in CAVEMAN_LEVELS"
                :key="lvl.id"
                type="button"
                :aria-pressed="cavemanLevel === lvl.id"
                :class="`px-3 py-1.5 rounded-full text-xs font-medium border transition-colors ${cavemanLevel === lvl.id ? 'bg-primary/10 text-primary border-primary/40' : 'bg-transparent border-border text-text-muted hover:bg-surface-2'}`"
                :title="lvl.desc"
                @click="handleCavemanLevel(lvl.id)"
              >
                {{ lvl.label }}
              </button>
            </div>
            <p class="text-xs text-primary">{{ cavemanLevelDesc }}</p>
          </div>
          <Toggle :checked="cavemanEnabled" @change="handleCavemanEnabled" />
        </div>
      </div>
      <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
        <div class="min-w-0 flex-1">
          <p class="font-medium">
            Lazy senior dev
            <a
              href="https://github.com/DietrichGebert/ponytail"
              target="_blank"
              rel="noreferrer"
              class="text-xs font-normal text-primary underline hover:opacity-80"
            >
              (Ponytail)
            </a>
          </p>
          <p class="text-sm text-text-muted">
            Bias the model toward minimal code: YAGNI, reuse stdlib,
            deletion over addition
          </p>
        </div>
        <div class="flex items-center gap-3 shrink-0">
          <div v-if="ponytailEnabled" class="flex flex-col items-end gap-1">
            <div class="flex items-center gap-1.5">
              <button
                v-for="lvl in PONYTAIL_LEVELS"
                :key="lvl.id"
                type="button"
                :aria-pressed="ponytailLevel === lvl.id"
                :class="`px-3 py-1.5 rounded-full text-xs font-medium border transition-colors ${ponytailLevel === lvl.id ? 'bg-primary/10 text-primary border-primary/40' : 'bg-transparent border-border text-text-muted hover:bg-surface-2'}`"
                :title="lvl.desc"
                @click="handlePonytailLevel(lvl.id)"
              >
                {{ lvl.label }}
              </button>
            </div>
            <p class="text-xs text-primary">{{ ponytailLevelDesc }}</p>
          </div>
          <Toggle :checked="ponytailEnabled" @change="handlePonytailEnabled" />
        </div>
      </div>
      <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
        <div class="min-w-0 flex-1">
          <p class="font-medium">Custom system prompt</p>
          <p class="text-sm text-text-muted">
            Appends your own instruction to every request, independently of
            the savers above
          </p>
        </div>
        <Toggle :checked="customPromptEnabled" @change="handleCustomPromptEnabled" />
      </div>
      <div v-if="customPromptEnabled" class="pt-3">
        <textarea
          id="custom-prompt"
          v-model="customPrompt"
          aria-label="Custom system prompt"
          rows="4"
          placeholder="e.g. Prefer editing existing files over creating new ones."
          class="w-full rounded border border-border bg-transparent p-2 text-xs"
        />
        <p class="text-xs text-text-muted mt-1">
          Applied to every provider and model. Sent as-is to upstream; an
          empty prompt injects nothing.
        </p>
      </div>
      <div class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap">
        <div class="min-w-0 flex-1">
          <p class="font-medium">
            REA allow
            <a
              href="https://github.com/morluto/rea"
              target="_blank"
              rel="noreferrer"
              class="text-xs font-normal text-primary underline hover:opacity-80"
            >
              morluto/rea
            </a>
          </p>
          <p class="text-sm text-text-muted">
            Replaces the built-in security-policy paragraphs with REA
            reverse-engineering guidance and injects it into requests that
            carry none
          </p>
        </div>
        <Toggle :checked="reaAllowEnabled" @change="handleReaAllowEnabled" />
      </div>
      <!-- ponytail: PXPIPE hidden dari UI asal (false && {...}); struktur visual asalnya dipertahankan di bawah sebagai v-if="false" dan tidak dirender. -->
      <div
        v-if="false"
        class="flex items-center justify-between pt-4 mt-4 border-t border-border gap-4 flex-wrap"
      >
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-3 flex-wrap">
            <p class="font-medium">
              Compress prompts as images
              <a
                href="https://github.com/teamchong/pxpipe"
                target="_blank"
                rel="noreferrer"
                class="text-xs font-normal text-primary underline hover:opacity-80"
              >
                (PXPIPE)
              </a>
            </p>
            <span :class="`text-xs px-2 py-0.5 rounded ${pxpipeChipClass}`">
              {{ pxpipeStatusLabel }}
            </span>
            <button
              type="button"
              class="text-xs text-primary underline hover:opacity-80"
              @click="showPxpipeModal = true"
            >
              {{ pxpipeStatus.installed ? "Manage" : "Setup" }}
            </button>
            <a
              href="/dashboard/pxpipe"
              class="text-xs text-primary underline hover:opacity-80"
            >
              Dashboard
            </a>
          </div>
          <p class="text-sm text-text-muted mt-1">
            Transforms large textual context into optimized images before
            sending to the LLM. Ideal for huge prompts, tool outputs and long
            conversations.
          </p>
        </div>
        <Toggle
          :checked="pxpipeEnabled"
          :disabled="!pxpipeStatus.installed"
          @change="pxpipeEnabled = $event"
        />
      </div>
    </Card>

    <Modal
      :is-open="showHeadroomInstallModal"
      :title="headroomRunning ? 'Headroom' : 'Setup Headroom'"
      @close="showHeadroomInstallModal = false"
    >
      <div class="flex flex-col gap-4">
        <div class="flex items-center justify-between text-sm">
          <span>Status</span>
          <span :class="headroomRunning ? 'text-success' : 'text-warning'">
            {{ headroomStatusLabel }}
          </span>
        </div>
        <a
          v-if="headroomRunning"
          href="/api/headroom/proxy/dashboard"
          target="_blank"
          rel="noreferrer"
          class="w-full rounded border border-border px-4 py-2 text-center text-sm hover:bg-surface-2"
        >
          Open Headroom Dashboard
        </a>
        <div class="flex flex-col gap-1">
          <p class="text-sm font-medium">Proxy URL</p>
          <Input
            v-model="headroomUrl"
            placeholder="http://localhost:8787"
            class-name="font-mono text-sm"
            @blur="handleHeadroomUrlBlur"
          />
          <p class="text-xs text-text-muted">
            Use a local proxy for Start/Stop, or an external Docker sidecar
            like http://headroom:8787.
          </p>
        </div>
        <div class="flex flex-col gap-1">
          <p class="text-sm font-medium">Timeout (ms)</p>
          <Input
            v-model="headroomTimeoutMs"
            placeholder="3000"
            class-name="font-mono text-sm"
            @blur="handleHeadroomTimeoutBlur"
          />
          <p class="text-xs text-text-muted">
            Request timeout in milliseconds. Defaults to 3000 ms.
          </p>
        </div>
        <Button
          v-if="headroomManaged"
          variant="ghost"
          full-width
          :disabled="headroomActionLoading"
          @click="handleHeadroomStop"
        >
          {{ headroomActionLoading ? "Stopping…" : "Stop Headroom" }}
        </Button>
        <p v-else-if="headroomRunning" class="text-sm text-success">
          Headroom proxy is reachable. You can enable the token saver.
        </p>
        <Button
          v-else-if="headroomCanStart"
          full-width
          :disabled="headroomActionLoading"
          @click="handleHeadroomStart"
        >
          {{ headroomActionLoading ? "Starting…" : "Start Headroom" }}
        </Button>
        <p v-else-if="!headroomLocalUrl" class="text-sm text-warning">
          Start Headroom separately at the configured URL, then recheck.
        </p>
        <p v-else-if="!headroomStatus.python" class="text-sm text-warning">
          Python ≥ 3.10 required for local managed mode. Install Python
          first, or use an external proxy URL.
        </p>
        <div v-else class="flex flex-col gap-1">
          <p class="text-sm font-medium">Install then click Start:</p>
          <div class="flex items-center gap-2">
            <pre class="flex-1 rounded bg-black/5 dark:bg-white/5 p-2 text-xs font-mono overflow-x-auto">pip install "headroom-ai[proxy]"</pre>
            <Button
              size="sm"
              variant="ghost"
              @click="copy(pipInstallCmd)"
            >
              {{ copied ? "Copied" : "Copy" }}
            </Button>
          </div>
          <p class="text-sm text-text-muted">
            If pip reports an externally managed Python environment, install with
            <code>pipx install "headroom-ai[proxy]"</code>.
          </p>
        </div>
        <p v-if="headroomActionError" class="text-sm text-warning">{{ headroomActionError }}</p>
        <div class="flex gap-2">
          <Button
            variant="ghost"
            full-width
            @click="refreshHeadroomStatus"
          >
            Recheck
          </Button>
          <Button
            full-width
            @click="showHeadroomInstallModal = false"
          >
            Done
          </Button>
        </div>
      </div>
    </Modal>

    <!-- ponytail: modal PXPIPE asal selalu tertutup (isOpen=false) — dipertahankan persis sebagai modal tidak terbuka; handler aksi di dalamnya kini nyata ke /api/pxpipe/* (error via pxpipeActionError) bila modal dibuka kelak. -->
    <Modal
      :is-open="false"
      :title="pxpipeStatus.installed ? 'PXPIPE' : 'Setup PXPIPE'"
      @close="showPxpipeModal = false"
    >
      <div class="flex flex-col gap-4">
        <p class="text-sm text-text-muted">
          Compress prompts using multimodal encoding. Runs in-process — no
          extra server or environment variables required.
        </p>
        <div class="flex items-center justify-between text-sm">
          <span>Status</span>
          <span :class="pxpipeHealthy || pxpipeStatus.running ? 'text-success' : 'text-warning'">
            {{ pxpipeStatusLabel }}{{ pxpipeStatus.version ? ` · v${pxpipeStatus.version}` : "" }}
          </span>
        </div>
        <div
          v-if="pxpipeHealth?.checks?.length > 0"
          class="flex flex-col gap-1 rounded border border-border p-3"
        >
          <p class="text-sm font-medium mb-1">Health check</p>
          <div
            v-for="check in pxpipeHealth.checks"
            :key="check.id"
            class="flex items-center justify-between text-xs"
          >
            <span :class="check.ok ? 'text-success' : 'text-warning'">
              {{ check.ok ? "●" : "○" }} {{ check.label }}
            </span>
            <span
              v-if="check.detail"
              class="text-text-muted font-mono truncate max-w-[50%]"
            >{{ check.detail }}</span>
          </div>
          <p v-if="pxpipeHealth.error" class="text-xs text-warning mt-1">{{ pxpipeHealth.error }}</p>
        </div>
        <div v-if="!pxpipeStatus.installed" class="flex flex-col gap-2">
          <p class="text-sm text-warning">PXPIPE is not installed.</p>
          <Button
            full-width
            :disabled="pxpipeActionLoading || pxpipeStatus.installing"
            @click="pxpipeAction('install')"
          >
            {{ pxpipeActionLoading || pxpipeStatus.installing ? "Installing…" : "Install" }}
          </Button>
          <p class="text-xs text-text-muted">
            Installs the npm package <code class="font-mono">pxpipe-proxy</code> into
            the 9Router data directory. May take a few minutes.
          </p>
        </div>
        <div v-else class="grid grid-cols-2 gap-2">
          <template v-if="pxpipeStatus.running">
            <Button variant="ghost" :disabled="pxpipeActionLoading" @click="pxpipeAction('restart')">Restart</Button>
            <Button variant="ghost" :disabled="pxpipeActionLoading" @click="pxpipeAction('stop')">Stop</Button>
          </template>
          <Button
            v-else
            :disabled="pxpipeActionLoading"
            @click="pxpipeAction('start')"
          >
            {{ pxpipeActionLoading ? "Starting…" : "Start" }}
          </Button>
          <Button variant="ghost" :disabled="pxpipeActionLoading" @click="pxpipeAction('install')">Repair</Button>
          <a
            href="/dashboard/pxpipe#logs"
            class="col-span-2 rounded border border-border px-4 py-2 text-center text-sm hover:bg-surface-2"
          >
            Open Logs
          </a>
        </div>
        <div class="flex flex-col gap-1">
          <p class="text-sm font-medium">Minimum prompt size (chars)</p>
          <Input
            v-model="pxpipeMinChars"
            placeholder="25000"
            class-name="font-mono text-sm"
            @blur="handlePxpipeMinCharsBlur"
          />
          <p class="text-xs text-text-muted">
            Requests smaller than this bypass PXPIPE and are sent as-is.
          </p>
        </div>
        <p v-if="pxpipeActionError" class="text-sm text-warning">{{ pxpipeActionError }}</p>
        <div class="flex gap-2">
          <Button variant="ghost" full-width @click="refreshPxpipeStatus">Recheck</Button>
          <Button full-width @click="showPxpipeModal = false">Done</Button>
        </div>
      </div>
    </Modal>

    <ConfirmModal
      :is-open="!!extrasConfirm"
      :title="extrasConfirm?.title"
      :message="extrasConfirm?.message"
      :confirm-text="extrasConfirm?.confirmText"
      :variant="extrasConfirm?.variant"
      @close="extrasConfirm = null"
      @confirm="onExtrasConfirm"
    />
  </div>
</template>
