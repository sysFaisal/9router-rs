// Suggested models from the real backend route GET /api/providers/suggested-models
// (?url=&type=). ponytail: route backend saat ini fail-closed {data:[]} sampai
// SSRF guard terport (lihat route.rs) — hasil apa adanya ditampilkan, tidak
// ada daftar karangan. Cache 10 menit dipertahankan seperti asal.
const cache = new Map();

export async function fetchSuggestedModels({ url, type } = {}) {
  const key = `${url || ""}|${type || ""}`;
  if (cache.has(key)) return cache.get(key);
  const params = new URLSearchParams({ url: url || "", type: type || "" });
  const res = await fetch(`/api/providers/suggested-models?${params.toString()}`, { credentials: "same-origin" });
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error ? String(data.error) : `HTTP ${res.status}`);
  const rows = Array.isArray(data?.data) ? data.data : [];
  cache.set(key, rows);
  return rows;
}
