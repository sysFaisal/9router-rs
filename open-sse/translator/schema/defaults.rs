//! Port dari 9router `open-sse/translator/schema/defaults.js`.
//! Shared translator default values (magic strings used across multiple translators).

/// `MODEL_FALLBACK` (defaults.js asal) — fallback model id when upstream chunk omits one.
pub const MODEL_FALLBACK: &str = "unknown";

/// `DEFAULT_IMAGE_MIME` (defaults.js asal) — default image mime when source omits it
/// (base64 blobs without a declared type).
pub const DEFAULT_IMAGE_MIME: &str = "image/png";
