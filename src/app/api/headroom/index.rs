//! Port dari 9router `src/app/api/headroom/index.js` (1:1).


//! Tree root `/headroom` (pola v1/models).
#[path = "status"]
pub mod status {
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
#[path = "extras"]
pub mod extras {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "proxy/[...path]"]
pub mod proxy {
    #[path = "route.rs"]
    pub mod route;
}
