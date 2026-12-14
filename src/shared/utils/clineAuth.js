// ponytail: static preview; asal re-export dari open-sse/shared/clineAuth.js yang belum terport, diganti stub kosong aman dengan signature sama.
export function getClineAccessToken() {
  return "";
}

export function getClineAuthorizationHeader() {
  return "";
}

export function buildClineHeaders(token, extraHeaders = {}) {
  return { ...extraHeaders };
}
