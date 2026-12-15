<!-- ponytail: port 1:1 dari 9router providers/[id]/AutoPingScheduleModal.js. Save PATCH /api/settings terdaftar di proxy.rs.rs dengan key provider (claudeAutoPing/codexAutoPing) sesuai kontrak config; onSave parent tetap diteruskan setelah PATCH sukses. Scheduler ping Rust masih stub (fail-closed), jadi menyimpan settings di sini tidak mengklaim ping berjalan. -->
<script setup>
import { computed, ref } from "vue";
import Button from "@/shared/components/Button.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import { cn } from "@/shared/utils/cn.js";

const props = defineProps({
  isOpen: { type: Boolean, required: true },
  onClose: { type: Function, required: true },
  onSave: { type: Function, required: true },
  connection: { type: Object, default: null },
  reactive: { type: Boolean, default: false },
  schedule: { type: Object, default: null },
});

const MODE_OPTIONS = [
  { value: "off", label: "Off", icon: "block" },
  { value: "reset", label: "On reset", icon: "bolt" },
  { value: "schedule", label: "Schedule", icon: "schedule" },
];

function getLocalTimezone() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}
const PING_SCHEDULE_DEFAULTS_LOCAL = { anchor: "09:30", windowHours: 5, slotsPerDay: 3 };

function parseAnchor(value) {
  const match = /^(\d{1,2}):(\d{2})$/.exec(String(value || "").trim());
  if (!match) return null;
  const hour = Number(match[1]);
  const minute = Number(match[2]);
  if (hour > 23 || minute > 59) return null;
  return { hour, minute };
}
function maxSlotsPerDay(windowHours) {
  return Math.max(1, Math.floor(24 / windowHours));
}
function getScheduleSlotLabels(schedule) {
  if (!schedule?.enabled) return [];
  const parts = parseAnchor(schedule.anchor) || parseAnchor(PING_SCHEDULE_DEFAULTS_LOCAL.anchor);
  const windowHours = Number(schedule.windowHours) || PING_SCHEDULE_DEFAULTS_LOCAL.windowHours;
  const slotsPerDay = Number(schedule.slotsPerDay) || PING_SCHEDULE_DEFAULTS_LOCAL.slotsPerDay;
  const labels = [];
  let total = parts.hour * 60 + parts.minute;
  for (let i = 0; i < slotsPerDay; i++) {
    const hh = String(Math.floor(total / 60) % 24).padStart(2, "0");
    const mm = String(total % 60).padStart(2, "0");
    labels.push(`${hh}:${mm}`);
    total += Math.round(windowHours * 60);
  }
  return labels;
}

function toFormState(schedule, reactive) {
  return {
    mode: schedule?.enabled === true ? "schedule" : reactive === true ? "reset" : "off",
    anchor: schedule?.anchor || PING_SCHEDULE_DEFAULTS_LOCAL.anchor,
    timezone: schedule?.timezone || getLocalTimezone(),
    windowHours: String(schedule?.windowHours ?? PING_SCHEDULE_DEFAULTS_LOCAL.windowHours),
    slotsPerDay: String(schedule?.slotsPerDay ?? PING_SCHEDULE_DEFAULTS_LOCAL.slotsPerDay),
  };
}

// Modal hanya di-render saat terbuka di asal, jadi state awal selalu segar.
const form = ref(toFormState(props.schedule, props.reactive));

const windowHours = computed(() => Number(form.value.windowHours));
const slotsPerDay = computed(() => Number(form.value.slotsPerDay));
const anchorValid = computed(() => Boolean(parseAnchor(form.value.anchor)));
const windowValid = computed(() => Number.isFinite(windowHours.value) && windowHours.value >= 0.5 && windowHours.value <= 24);
const slotsMax = computed(() => (windowValid.value ? maxSlotsPerDay(windowHours.value) : 24));
const slotsValid = computed(() => Number.isInteger(slotsPerDay.value) && slotsPerDay.value >= 1 && slotsPerDay.value <= slotsMax.value);
const canSaveSchedule = computed(() => anchorValid.value && windowValid.value && slotsValid.value);
const canSave = computed(() => form.value.mode !== "schedule" || canSaveSchedule.value);
const scheduleSlots = computed(() =>
  canSaveSchedule.value
    ? getScheduleSlotLabels({ enabled: true, anchor: form.value.anchor, windowHours: windowHours.value, slotsPerDay: slotsPerDay.value })
    : [],
);
const coverageEnd = computed(() => {
  if (!scheduleSlots.value.length || !windowValid.value) return "";
  const { hour, minute } = parseAnchor(form.value.anchor);
  const total = Math.round(hour * 60 + minute + slotsPerDay.value * windowHours.value * 60) % 1440;
  return `${String(Math.floor(total / 60)).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`;
});

function update(patch) {
  form.value = { ...form.value, ...patch };
}

const settingsKeyByProvider = { claude: "claudeAutoPing", codex: "codexAutoPing" };
const savingSchedule = ref(false);
const saveError = ref("");

async function handleSave() {
  if (!canSave.value || savingSchedule.value) return;
  const result = {
    reactive: form.value.mode === "reset",
    schedule:
      form.value.mode === "schedule"
        ? { enabled: true, anchor: form.value.anchor, timezone: form.value.timezone, windowHours: windowHours.value, slotsPerDay: slotsPerDay.value }
        : { enabled: false },
  };
  const provider = props.connection?.provider;
  const settingsKey = provider ? settingsKeyByProvider[provider] : null;
  const connectionId = props.connection?.id;
  if (settingsKey && connectionId) {
    savingSchedule.value = true;
    saveError.value = "";
    try {
      const getRes = await fetch("/api/settings", { credentials: "same-origin" });
      const current = await getRes.json().catch(() => ({}));
      if (!getRes.ok) {
        saveError.value = current.error || `Failed to load settings (${getRes.status})`;
        return;
      }
      const existing = current?.[settingsKey] && typeof current[settingsKey] === "object" ? current[settingsKey] : {};
      const nextConfig = {
        ...existing,
        connections: { ...(existing.connections || {}), [connectionId]: result.reactive },
        schedules: { ...(existing.schedules || {}), [connectionId]: result.schedule },
      };
      const patchRes = await fetch("/api/settings", {
        method: "PATCH",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ [settingsKey]: nextConfig }),
      });
      const patchData = await patchRes.json().catch(() => ({}));
      if (!patchRes.ok) {
        saveError.value = patchData.error || `Failed to save auto-ping settings (${patchRes.status})`;
        return;
      }
    } catch {
      saveError.value = "Failed to save auto-ping settings";
      return;
    } finally {
      savingSchedule.value = false;
    }
  }
  props.onSave?.(result);
  props.onClose();
}
</script>

<template>
  <Modal :is-open="isOpen" title="Auto-ping settings" size="lg" @close="onClose">
    <div class="flex flex-col gap-4">
      <p class="text-sm text-text-muted">
        Configure automated quota pings{{ connection?.name ? ` for ${connection.name}` : "" }} — pick one mode.
      </p>
      <p v-if="saveError" class="text-xs text-red-500 break-words">{{ saveError }}</p>

      <div class="grid grid-cols-3 gap-1 rounded-[10px] bg-surface-2 p-1">
        <button
          v-for="option in MODE_OPTIONS"
          :key="option.value"
          type="button"
          :class="cn(
            'flex h-9 items-center justify-center gap-1.5 rounded-[8px] px-3 text-sm font-medium transition-all',
            form.mode === option.value ? 'bg-surface text-text-main shadow-sm' : 'text-text-muted hover:text-text-main',
          )"
          @click="update({ mode: option.value })"
        >
          <span class="material-symbols-outlined text-[15px] leading-none">{{ option.icon }}</span>
          <span>{{ option.label }}</span>
        </button>
      </div>

      <p v-if="form.mode === 'reset'" class="text-xs text-text-muted">
        Pings right after the 5h quota window resets, so a new window starts immediately.
      </p>

      <div v-if="form.mode === 'schedule'" class="flex flex-col gap-4">
        <p class="text-xs text-text-muted">
          Pings at fixed local times so the 5h windows align with your workday.
        </p>

        <div class="grid grid-cols-1 gap-4 sm:grid-cols-3">
          <Input
            label="Anchor time"
            type="time"
            :model-value="form.anchor"
            :error="anchorValid ? undefined : 'Use HH:MM'"
            input-class-name="ring-1 ring-black/10 dark:ring-white/15"
            @update:model-value="update({ anchor: $event })"
          />
          <Input
            label="Window (hours)"
            type="number"
            min="0.5"
            max="24"
            step="0.5"
            :model-value="form.windowHours"
            :error="windowValid ? undefined : '0.5 – 24'"
            input-class-name="ring-1 ring-black/10 dark:ring-white/15"
            @update:model-value="update({ windowHours: $event })"
          />
          <Input
            label="Pings per day"
            type="number"
            min="1"
            :max="String(slotsMax)"
            step="1"
            :model-value="form.slotsPerDay"
            :error="slotsValid ? undefined : `1 – ${slotsMax}`"
            :hint="slotsValid ? `Max ${slotsMax}` : undefined"
            input-class-name="ring-1 ring-black/10 dark:ring-white/15"
            @update:model-value="update({ slotsPerDay: $event })"
          />
        </div>

        <div v-if="scheduleSlots.length > 0" class="rounded-[10px] bg-surface-2 px-3 py-2.5">
          <p class="text-xs font-medium uppercase tracking-wide text-text-muted">
            Daily slots ({{ form.timezone }})
          </p>
          <p class="mt-1 text-sm font-medium text-text-main">{{ scheduleSlots.join("  →  ") }}</p>
          <p class="mt-1 text-xs text-text-muted">
            Covers {{ scheduleSlots[0] }} – {{ coverageEnd }}, then pauses until {{ scheduleSlots[0] }} next day.
          </p>
        </div>
      </div>
    </div>
    <template #footer>
      <Button variant="secondary" :disabled="savingSchedule" @click="onClose">Cancel</Button>
      <Button :loading="savingSchedule" :disabled="!canSave || savingSchedule" @click="handleSave">{{ savingSchedule ? "Saving…" : "Save" }}</Button>
    </template>
  </Modal>
</template>
