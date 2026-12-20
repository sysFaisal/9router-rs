//! Tree oauth. Coordinator: #[path="app/api/oauth/index.rs"] pub mod oauth_api;
#[path = "[provider]"]
pub mod dynamic_provider {
    #[path = "[action]"]
    pub mod dynamic_action {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "codex"]
pub mod codex {
    #[path = "bulk-import"]
    pub mod bulk_import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "import-token"]
    pub mod import_token {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "commandcode"]
pub mod commandcode {
    #[path = "auto-import"]
    pub mod auto_import {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "cursor"]
pub mod cursor {
    #[path = "auto-import"]
    pub mod auto_import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "import"]
    pub mod import {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "gitlab"]
pub mod gitlab {
    #[path = "pat"]
    pub mod pat {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "grok-cli"]
pub mod grok_cli {
    #[path = "bulk-import"]
    pub mod bulk_import {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "iflow"]
pub mod iflow {
    #[path = "cookie"]
    pub mod cookie {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "kiro"]
pub mod kiro {
    #[path = "api-key"]
    pub mod api_key {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "auto-import"]
    pub mod auto_import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "import"]
    pub mod import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "import-cli-proxy"]
    pub mod import_cli_proxy {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "social-authorize"]
    pub mod social_authorize {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "social-exchange"]
    pub mod social_exchange {
        #[path = "route.rs"]
        pub mod route;
    }
}
#[path = "xiaomi-mimo"]
pub mod xiaomi_mimo {
    #[path = "api-key"]
    pub mod api_key {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "auto-import"]
    pub mod auto_import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "login"]
    pub mod login {
        #[path = "start"]
        pub mod start {
            #[path = "route.rs"]
            pub mod route;
        }
        #[path = "status"]
        pub mod status {
            #[path = "route.rs"]
            pub mod route;
        }
    }
}
#[path = "zed"]
pub mod zed {
    #[path = "auto-import"]
    pub mod auto_import {
        #[path = "route.rs"]
        pub mod route;
    }
    #[path = "import"]
    pub mod import {
        #[path = "route.rs"]
        pub mod route;
    }
}
