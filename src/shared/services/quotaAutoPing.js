// ponytail: no-op aman di runtime client; asal menjalankan scheduler ping kuota (timer + request ke provider) — semua aksi jaringan/timer menjadi no-op di runtime client. Hanya pemeriksaan pengaturan murni yang dipertahankan.
import { QUOTA_AUTOPING_CONFIG } from "@/shared/constants/config.js";
import { normalizePingSchedule } from "./quotaPingSchedule.js";

const C = QUOTA_AUTOPING_CONFIG;

export async function runQuotaAutoPingTick(deps, state) {
  return undefined;
}

export function startQuotaAutoPing() {
  return undefined;
}

export function stopQuotaAutoPing() {
  return undefined;
}

// An opted-in account or a single enabled schedule is enough to need the scheduler.
export function hasAnyAutoPingEnabled(settings) {
  return Object.values(C.providers).some((providerConfig) => {
    const config = settings?.[providerConfig.settingsKey];
    return Object.values(config?.connections || {}).some(Boolean)
      || Object.values(config?.schedules || {}).some((schedule) => normalizePingSchedule(schedule) !== null);
  });
}

export function configureQuotaAutoPing(settings) {
  return undefined;
}
