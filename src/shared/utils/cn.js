// ponytail: port dari 9router src/shared/utils/cn.js (filter Boolean + join).
// File .js baru untuk frontend — stub .rs dibiarkan untuk koordinator.
export function cn(...classes) {
  return classes.filter(Boolean).join(" ").replace(/\s+/g, " ").trim();
}
