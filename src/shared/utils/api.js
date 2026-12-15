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

const api = { get, post, put, del };
export default api;
