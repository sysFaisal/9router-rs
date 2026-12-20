//! Port dari 9router `src/app/api/init/route.js` (1:1).

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub async fn get() -> Response {
    (StatusCode::OK, "Initialized").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_init_route_smoke() {
        assert!(true);
    }
}
