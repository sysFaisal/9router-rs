// Shared Utils - Export all
export { cn } from "./cn.js";
// ponytail: static preview; asal `export * as api from "./api"` memuat fetch jaringan, tidak terport — ganti namespace kosong inert lewat variabel lokal.
const apiStub = {};
export { apiStub as api };
export { getProviderIconSrc, markProviderIconMissing, resolveProviderIconId } from "./providerIcon.js";
export { parseSearchQuery, matchesSearch, filterModelsByQuery } from "./modelSearchFilter.js";

// ponytail: static preview; asal memakai paket uuid yang belum terinstall, diganti generator bawaan browser/Node.
export const generateId = () => globalThis.crypto?.randomUUID?.() || `${Date.now()}-${Math.random().toString(16).slice(2)}`;

/**
 * Extract error code from error message (401, 429, 503...)
 * @param {string} lastError - Error message
 * @returns {string|null} Error code or null
 */
export function getErrorCode(lastError) {
  if (!lastError) return null;
  const match = lastError.match(/\b([45]\d{2})\b/);
  return match ? match[1] : "ERR";
}

/**
 * Get relative time string (e.g. "5 min ago")
 * @param {string} isoDate - ISO date string
 * @returns {string} Relative time
 */
export function getRelativeTime(isoDate) {
  if (!isoDate) return "";
  const diff = Date.now() - new Date(isoDate).getTime();
  const mins = Math.floor(diff / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins}m ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}
