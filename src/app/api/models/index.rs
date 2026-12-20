//! Tree root `/api/models` (port dari 9router `src/app/api/models/`).
//! Koordinator mendaftarkan di `src/proxy.rs` (path persis):
//! - `GET    /api/models`                → `models_api::root::get`
//! - `PUT    /api/models`                → `models_api::root::put`
//! - `GET    /api/models/alias`          → `models_api::alias::get`
//! - `PUT    /api/models/alias`          → `models_api::alias::put`
//! - `DELETE /api/models/alias`          → `models_api::alias::delete`
//! - `GET    /api/models/availability`   → `models_api::availability::get`
//! - `POST   /api/models/availability`   → `models_api::availability::post`
//! - `GET    /api/models/catalog-sync`   → `models_api::catalog_sync::get`
//! - `POST   /api/models/catalog-sync`   → `models_api::catalog_sync::post`
//! - `GET    /api/models/custom`         → `models_api::custom::get`
//! - `POST   /api/models/custom`         → `models_api::custom::post`
//! - `DELETE /api/models/custom`         → `models_api::custom::delete`
//! - `GET    /api/models/disabled`       → `models_api::disabled::get`
//! - `POST   /api/models/disabled`       → `models_api::disabled::post`
//! - `DELETE /api/models/disabled`       → `models_api::disabled::delete`
//! - `POST   /api/models/test`           → `models_api::test::post` (`ping.rs` = helper non-route)

#[path = "route.rs"]
pub mod root;

#[path = "alias"]
pub mod alias {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "availability"]
pub mod availability {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "catalog-sync"]
pub mod catalog_sync {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "custom"]
pub mod custom {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "disabled"]
pub mod disabled {
    #[path = "route.rs"]
    pub mod route;
}

#[path = "test"]
pub mod test {
    #[path = "ping.rs"]
    pub mod ping;
    #[path = "route.rs"]
    pub mod route;
}
