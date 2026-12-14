// ponytail: static preview; asal membaca node-machine-id + file sistem + secret CLI server, diganti no-op aman tanpa akses jaringan/disk.
export async function getConsistentMachineId() {
  return "";
}

/**
 * ponytail: static preview; asal membaca machine-id dari disk server, diganti no-op aman.
 */
export async function getRawMachineId() {
  return "";
}

/**
 * Check if we're running in browser or server environment
 * @returns {boolean} True if in browser, false if in server
 */
export function isBrowser() {
  return typeof window !== "undefined";
}
