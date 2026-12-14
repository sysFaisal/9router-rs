//! Port dari 9router `src/app/api/mcp/index.js` (1:1).


//! Tree root `/mcp` (pola v1/models).
#[path = "[plugin]"]
pub mod plugin {
    #[path = "sse"]
    pub mod sse {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "message"]
    pub mod message {
        #[path = "route.rs"]
        pub mod route;
    }
}
