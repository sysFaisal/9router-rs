//! Shim re-export — implementasi kanonik kini di lokasi upstream:
//! `src/shared/utils/keyAccess.js` (`stub_shared_utils_keyAccess`) dan
//! `src/shared/constants/keyAccess.js` (`stub_shared_constants_keyAccess`).
//! File ini mempertahankan jalur `crate::db::repos::keyAccess::*` yang
//! dipakai pemanggil lama (apiKeysRepo, barrel db/index) tanpa duplikasi.
#![allow(dead_code)]

pub use crate::stub_shared_constants_keyAccess::{
    key_access_denied_message, KEY_ACCESS_COMBO_OWNER, KEY_ACCESS_MAX_ENTRIES,
    KEY_ACCESS_MAX_ENTRY_LENGTH, KEY_ACCESS_PROVIDER_AS_MODEL_KINDS,
};
pub use crate::stub_shared_utils_keyAccess::{
    key_access_from_columns, key_access_to_columns, normalize_allow_list,
    validate_key_access_input,
};

/// `KEY_ACCESS_UNRESTRICTED` asal — re-export fungsi factory konstanta.
pub use crate::stub_shared_constants_keyAccess::key_access_unrestricted;

pub fn module_name() -> &'static str {
    "src/shared/utils/keyAccess.js"
}
