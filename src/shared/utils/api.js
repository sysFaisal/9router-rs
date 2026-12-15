// HTTP helpers same-origin. Error message is taken from the server body
// ({error}) when present; callers surface it as-is instead of showing fake data.
async function request(method, url, data, options = {}) {
  const res = await fetch(url, {
    credentials: "same-origin",
    headers: { "Content-Type": "application/json", ...(options.headers || {}) },
    ...(data !== undefined ? { body: JSON.stringify(data) } : {}),
    ...options,
    method,
  });
  const body = await res.json().catch(() => null);
  if (!res.ok) throw new Error(body?.error ? String(body.error) : `HTTP ${res.status}`);
  return body ?? {};
}

export async function get(url, options = {}) {
  return request("GET", url, undefined, options);
}

export async function post(url, data, options = {}) {
  return request("POST", url, data, options);
}

export async function put(url, data, options = {}) {
  return request("PUT", url, data, options);
}

export async function del(url, options = {}) {
  return request("DELETE", url, undefined, options);
}

// ponytail: cache GET pendek (TTL per-call) untuk payload besar yang sering di-refetch saat pindah halaman, mis. /api/providers/catalog (~213KB) dan /api/connections (~68KB). Mutasi otomatis purge supaya state tidak basi sesudah aksi tulis. Upgrade path: SWR bila data berubah dari tab lain perlu seketika.
const getCache = new Map();
export async function cachedGet(url, ttlMs = 10000, options = {}) {
  const hit = getCache.get(url);
  if (hit && Date.now() - hit.at < ttlMs) return hit.body;
  const body = await get(url, options);
  getCache.set(url, { at: Date.now(), body });
  return body;
}
export function purgeGetCache(prefix) {
  for (const key of getCache.keys()) if (!prefix || key.startsWith(prefix)) getCache.delete(key);
}

const api = { get, post, put, del, cachedGet, purgeGetCache };
export default api;
