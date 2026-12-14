// ponytail: port 1:1 dari 9router src/i18n/preference.js — key storage
// "9router.locale", cookie "locale", endpoint /api/locale mengikuti asal.
import { DEFAULT_LOCALE, LOCALE_COOKIE, isSupportedLocale, normalizeLocale } from "./config.js";

const LOCALE_STORAGE_KEY = "9router.locale";

export function getPreferredLocale() {
  if (typeof window === "undefined") return DEFAULT_LOCALE;

  try {
    const stored = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    if (isSupportedLocale(stored)) return stored;
  } catch {
    // Storage can be blocked by browser settings.
  }

  const prefix = `${LOCALE_COOKIE}=`;
  const cookie = document.cookie.split(";").map((part) => part.trim())
    .find((part) => part.startsWith(prefix));
  try {
    return cookie ? normalizeLocale(decodeURIComponent(cookie.slice(prefix.length))) : DEFAULT_LOCALE;
  } catch {
    return DEFAULT_LOCALE;
  }
}

// ponytail: static preview; ganti dengan respons API asal saat endpoint area ini terport.
export async function savePreferredLocale(locale) {
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Storage can be blocked by browser settings.
  }
}
