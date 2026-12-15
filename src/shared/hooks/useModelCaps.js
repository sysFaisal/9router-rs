// Model capabilities from GET /api/models (backend computes caps per model
// in route.rs caps_value). ponytail: tabel JS asal tidak terport; getCaps
// menyelesaikan dari peta hasil fetch backend, lantai bawaan hanya bila
// model memang tidak ada di katalog (bukan data karangan per-provider).
let capsPromise = null;
const capsByFull = {};
const capsById = {};

function floorCaps() {
  return { vision: false, search: false, reasoning: false, contextWindow: 200000, maxOutput: 64000 };
}

export function resolveCaps(byFull, byId, key) {
  if (!key) return null;
  if (byFull?.[key]) return byFull[key];
  const bare = key.includes("/") ? key.slice(key.indexOf("/") + 1) : key;
  if (byId?.[bare]) return byId[bare];
  return floorCaps();
}

async function loadCaps() {
  if (!capsPromise) {
    capsPromise = (async () => {
      const res = await fetch("/api/models", { credentials: "same-origin" });
      const data = await res.json().catch(() => null);
      if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
      const items = Array.isArray(data?.models) ? data.models : [];
      for (const m of items) {
        if (!m?.caps || typeof m.caps !== "object") continue;
        const full = String(m.fullModel || (m.model ? `${m.provider}/${m.model}` : "")).trim();
        if (full) capsByFull[full] = m.caps;
        if (m.model && !capsById[String(m.model)]) capsById[String(m.model)] = m.caps;
      }
      return capsByFull;
    })().catch((e) => { capsPromise = null; throw e; });
  }
  return capsPromise;
}

export function useModelCaps() {
  const getCaps = (key) => resolveCaps(capsByFull, capsById, key);
  return { getCaps, ready: loadCaps().catch(() => null) };
}
