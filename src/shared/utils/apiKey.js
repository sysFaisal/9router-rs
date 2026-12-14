// ponytail: static preview; asal memakai crypto Node + secret env server, diganti no-op agar tidak menyimpan/membuat kredensial di browser.
export function generateApiKeyWithMachine() {
  return { key: "", keyId: "" };
}

/**
 * Parse API key and extract machineId + keyId
 * Supports both formats:
 * - New: sk-{machineId}-{keyId}-{crc8}
 * - Old: sk-{random8}
 * @param {string} apiKey
 * @returns {{ machineId: string, keyId: string, isNewFormat: boolean } | null}
 */
export function parseApiKey(apiKey) {
  if (!apiKey || !apiKey.startsWith("sk-")) return null;
  const parts = apiKey.split("-");
  // New format: sk-{machineId}-{keyId}-{crc8} = 4 parts (format-only, tanpa verifikasi CRC server)
  if (parts.length === 4) {
    const [, machineId, keyId] = parts;
    return { machineId, keyId, isNewFormat: true };
  }
  // Old format: sk-{random8} = 2 parts
  if (parts.length === 2) {
    return { machineId: null, keyId: parts[1], isNewFormat: false };
  }
  return null;
}

/**
 * Verify API key CRC (only for new format)
 * ponytail: verifikasi CRC butuh secret server; selalu false untuk format baru di mode static.
 * @param {string} apiKey
 * @returns {boolean}
 */
export function verifyApiKeyCrc(apiKey) {
  const parsed = parseApiKey(apiKey);
  if (!parsed) return false;
  if (!parsed.isNewFormat) return true;
  return false;
}

/**
 * Check if API key is new format (contains machineId)
 * @param {string} apiKey
 * @returns {boolean}
 */
export function isNewFormatKey(apiKey) {
  const parsed = parseApiKey(apiKey);
  return parsed?.isNewFormat === true;
}
