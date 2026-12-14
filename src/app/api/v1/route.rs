//! Port dari 9router `src/app/api/v1/route.js`:
//! `export { GET, OPTIONS } from "./models/route";` — root /v1 = /v1/models.
//! ponytail: delegasi ke handler v1/models yang SUDAH ter-wire (dilarang
//! disentuh slice ini); koordinator menunjuk GET /v1 ke
//! `crate::proxy::v1_models::route::get` langsung atau re-export ini.

pub use crate::proxy::v1_models::route::{get, options};
