//! Dashboard/auth shell ported 1:1 from the Vue layout components.
//!
//! Integration for the coordinator (do not wire `lib.rs` here):
//! - `pub mod layout;` in `crates/frontend/src/lib.rs`.
//! - Wrap the app in `<Router>` from `leptos_router` so `use_location()` in
//!   `Sidebar`/`Header`/`DashboardLayout` resolves. Nested form:
//!   `<ParentRoute path=path!("/dashboard") view=|| view!{ <DashboardLayout><Outlet/></DashboardLayout> }>`
//!   with child `<Route>`s. Flat form: each dashboard page route renders
//!   `<DashboardLayout>{page}</DashboardLayout>` directly.
//! - `AuthLayout` needs only `children`; no router context required.

pub mod auth_layout;
pub mod dashboard_layout;
pub mod header;
pub mod sidebar;

pub use auth_layout::*;
pub use dashboard_layout::*;
pub use header::*;
pub use sidebar::*;
