//! Tree root `/pxpipe` (port dari 9router `src/app/api/pxpipe/`).
//! Koordinator daftarkan SATU tree ini di `src/proxy.rs` / `src/main.rs` sesuai pola v1/models.

#[path = "status"]
pub mod status {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "stats"]
pub mod stats {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "logs"]
pub mod logs {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "health"]
pub mod health {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "start"]
pub mod start {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "stop"]
pub mod stop {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "restart"]
pub mod restart {

    #[path = "route.rs"]
    pub mod route;

}

#[path = "install"]
pub mod install {

    #[path = "route.rs"]
    pub mod route;

}
