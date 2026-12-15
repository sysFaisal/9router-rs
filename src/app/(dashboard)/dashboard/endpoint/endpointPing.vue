<!-- ponytail: port 1:1 dari 9router endpoint/endpointPing.js. Probe browser fetch(url + "/api/health", {mode:"cors"}); timeout CLIENT_PING_TIMEOUT_MS dari endpointConstants (identik upstream). -->
<script>
import { CLIENT_PING_TIMEOUT_MS } from "./endpointConstants.vue";

export async function clientPingUrl(url) {
  if (!url) return false;
  try {
    const res = await fetch(`${url}/api/health`, {
      mode: "cors",
      cache: "no-store",
      signal: AbortSignal.timeout(CLIENT_PING_TIMEOUT_MS),
    });
    return res.ok;
  } catch { return false; }
}

export async function clientPingAny(...urls) {
  const checks = urls.filter(Boolean).map(clientPingUrl);
  if (!checks.length) return false;
  return new Promise((resolve) => {
    let pending = checks.length;
    checks.forEach((p) => p.then((ok) => {
      if (ok) resolve(true);
      else if (--pending === 0) resolve(false);
    }));
  });
}
</script>

<template>
  <span />
</template>
