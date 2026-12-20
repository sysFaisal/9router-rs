//! Tree providers. Coordinator: #[path="app/api/providers/index.rs"] pub mod providers_api;
#[path = "route.rs"]
pub mod route;
#[path = "[id]"]
pub mod by_id {
    #[path = "route.rs"]
    pub mod route;
    #[path = "models"]
    pub mod models {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "overrides"]
    pub mod overrides {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "test"]
    pub mod test {
        #[path = "route.rs"]
        pub mod route;
        #[path = "testUtils.rs"]
        pub mod testUtils;
    }
    #[path = "test-models"]
    pub mod test_models {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "catalog"]
pub mod catalog {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "client"]
pub mod client {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "kilo"]
pub mod kilo {
    #[path = "free-models"]
    pub mod free_models {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "suggested-models"]
pub mod suggested_models {
    #[path = "filters.rs"]
    pub mod filters;
    #[path = "route.rs"]
    pub mod route;
}
#[path = "test-batch"]
pub mod test_batch {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "validate"]
pub mod validate {
    #[path = "route.rs"]
    pub mod route;
}
#[path = "web-login"]
pub mod web_login {
    #[path = "route.rs"]
    pub mod route;
}
