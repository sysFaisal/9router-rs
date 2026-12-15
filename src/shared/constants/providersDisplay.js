// UI display config — display fields come from the backend provider catalog
// (GET /api/providers/catalog, registry Rust). ponytail: registry JS asal
// tidak terport; PROVIDER_DISPLAY diisi loadProviderDisplay() dari katalog
// nyata, bukan konstanta lokal. Sampai fetch selesai, map kosong.
export const RISK_NOTICE = "⚠️ Risk Notice: This provider uses a subscription/OAuth session not officially licensed for proxy/router use. Account may be restricted or banned. Use at your own risk.";

export const PROVIDER_DISPLAY = {};

const resolveDisplay = (d) =>
  d && d.deprecationNotice === "RISK_NOTICE" ? { ...d, deprecationNotice: RISK_NOTICE } : d;

export async function loadProviderDisplay() {
  const res = await fetch("/api/providers/catalog?lite=1", { credentials: "same-origin" });
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
  if (!data || !Array.isArray(data.providers)) throw new Error("Invalid provider catalog response");
  for (const k of Object.keys(PROVIDER_DISPLAY)) delete PROVIDER_DISPLAY[k];
  for (const p of data.providers) {
    if (!p || !String(p.id || "").trim()) continue;
    PROVIDER_DISPLAY[String(p.id)] = resolveDisplay({
      name: p.name, color: p.color, textIcon: p.textIcon, alias: p.alias,
      ...(p.deprecationNotice ? { deprecationNotice: p.deprecationNotice } : {}),
    });
  }
  return PROVIDER_DISPLAY;
}
