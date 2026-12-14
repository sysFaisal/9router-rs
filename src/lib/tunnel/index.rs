//! Port dari 9router `src/lib/tunnel/index.js` (1:1) — re-export surface.
//!
//! ponytail: Rust memakai path modul `crate::stub_lib_tunnel_*` langsung
//! (pola wiring koordinator); modul ini menyediakan alias nama JS persis
//! untuk permukaan publik yang dipakai `src/app/api/tunnel/*` asal.

pub use crate::stub_lib_tunnel_cloudflare_cloudflared::{
    ensure_cloudflared, get_download_status, is_cloudflared_running, kill_cloudflared,
};
pub use crate::stub_lib_tunnel_cloudflare_healthCheck::probe_url_alive as probe_cloudflare_alive;
pub use crate::stub_lib_tunnel_cloudflare_manager::{
    disable_tunnel, enable_tunnel, get_tunnel_service, get_tunnel_status,
    is_tunnel_manually_disabled, is_tunnel_reconnecting, set_tunnel_unexpected_exit_callback,
};
pub use crate::stub_lib_tunnel_shared_internetCheck::check_internet;
pub use crate::stub_lib_tunnel_shared_state::{generate_short_id, load_state};
pub use crate::stub_lib_tunnel_shared_watchdogConfig::{
    NETWORK_CHECK_INTERVAL_MS, NETWORK_SETTLE_MS, RESTART_COOLDOWN_MS, VIRTUAL_IFACE_REGEX,
    WATCHDOG_INTERVAL_MS,
};
pub use crate::stub_lib_tunnel_tailscale_healthCheck::probe_url_alive as probe_tailscale_alive;
pub use crate::stub_lib_tunnel_tailscale_manager::{
    disable_tailscale, enable_tailscale, get_tailscale_service, get_tailscale_status,
    is_tailscale_reconnecting,
};
pub use crate::stub_lib_tunnel_tailscale_tailscale::{
    get_tailscale_bin, install_tailscale, is_daemon_alive, is_system_daemon_running,
    is_tailscale_installed, is_tailscale_logged_in, is_tailscale_logged_in_strict,
    is_tailscale_running, is_tailscale_running_strict, start_daemon_with_password, start_funnel,
    start_login,
};

/// `TAILSCALE_SOCKET` (JS const export).
pub fn tailscale_socket_path() -> std::path::PathBuf {
    crate::stub_lib_tunnel_tailscale_tailscale::tailscale_socket()
}
