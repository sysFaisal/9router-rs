// ponytail: machine-id tidak dibaca di client; no-op aman tanpa akses jaringan/disk.
export async function getConsistentMachineId() {
  return "";
}

/**
 * ponytail: machine-id tidak dibaca di client; no-op aman.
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
