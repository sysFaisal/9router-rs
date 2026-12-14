//! Port dari 9router `src/app/api/translator/index.js` (1:1).


//! Tree root `/translator` (pola v1/models).
#[path = "load"]
pub mod load {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "save"]
pub mod save {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "console-logs"]
pub mod console_logs {
    #[path = "route.rs"]
    pub mod route;
    #[path = "stream"]
    pub mod stream {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "translate"]
pub mod translate {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "send"]
pub mod send {
    #[path = "route.rs"]
    pub mod route;
}
