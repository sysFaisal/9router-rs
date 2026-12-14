//! Port 1:1 dari 9router `src/lib/localDb.js` (21 baris).
//!
//! Shim kompatibilitas: re-export persis daftar nama dari
//! `src/lib/db/index.js` asal — di Rust `src/lib/db/index.rs` (modul `crate::db`,
//! sudah terport penuh, 0 stub). File ini hanya meneruskan nama-nama itu
//! (perilaku shim 1:1, tanpa DB engine baru).
//!
//! Catatan nama: JS `getSettings` (tanpa args, global singleton di asal)
//! menjadi `get_settings(db: &DbPool)` di modul db — semua fungsi db di Rust
//! menerima `&DbPool` sebagai argumen pertama (pengganti getAdapter()
//! global JS, lihat header `src/lib/db/index.rs`). Re-export di sini
//! mempertahankan nama persis modul db.

pub use crate::db::{
    add_custom_model, cleanup_provider_connections, create_api_key, create_combo,
    create_provider_connection, create_provider_node, create_proxy_pool, delete_api_key,
    delete_combo, delete_custom_model, delete_model_alias, delete_provider_connection,
    delete_provider_connections_by_provider, delete_provider_node, delete_proxy_pool,
    export_db, get_api_key_by_id, get_api_key_by_key, get_api_keys, get_combo_by_id,
    get_combo_by_name, get_combos, get_cloud_url, get_custom_models, get_mitm_alias,
    get_model_aliases, get_pricing, get_pricing_for_model, get_provider_connection_by_id,
    get_provider_connections, get_provider_node_by_id, get_provider_nodes, get_proxy_pool_by_id,
    get_proxy_pools, get_settings, import_db, is_cloud_enabled, reorder_provider_connections,
    reset_all_pricing, reset_pricing, set_mitm_alias_all, set_model_alias, update_api_key,
    update_combo, update_pricing, update_provider_connection, update_provider_node,
    update_proxy_pool, validate_api_key,
};

pub fn module_name() -> &'static str {
    "src/lib/localDb.js"
}
