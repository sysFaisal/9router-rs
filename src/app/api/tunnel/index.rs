//! Tree root `/tunnel` (port dari 9router `src/app/api/tunnel/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "status"]
pub mod status {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "tailscale-check"]
pub mod tailscale_check {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "enable"]
pub mod enable {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "disable"]
pub mod disable {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "tailscale-enable"]
pub mod tailscale_enable {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "tailscale-disable"]
pub mod tailscale_disable {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "tailscale-install"]
pub mod tailscale_install {

    #[path = "route.rs"]
    pub mod route;

}
