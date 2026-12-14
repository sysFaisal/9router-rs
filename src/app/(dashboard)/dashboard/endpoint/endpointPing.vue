<!-- ponytail: port visual dari 9router endpoint/endpointPing.js. Probe browser asal memakai AbortSignal.timeout + mode cors; di slice statis ini diganti no-op yang selalu false (TUNNEL_PING_* tidak dipakai untuk jaringan). -->
<script>
export async function clientPingUrl(url) {
  if (!url) return false;
  // ponytail: static slice — ping endpoint non-operasional, tidak ada jaringan.
  return false;
}

export async function clientPingAny(...urls) {
  const checks = urls.filter(Boolean).map(clientPingUrl);
  if (!checks.length) return false;
  return false;
}
</script>

<template>
  <span />
</template>
