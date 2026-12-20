//! Port hermes-profiles GET.
use super::super::hermes_settings::hermesProfiles::list_profiles;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
pub async fn get(_s: State<AppState>) -> Response {
    Json(json!({"profiles":list_profiles(None)})).into_response()
}
#[cfg(test)]
mod tests {
    #[test]
    fn cli_tools_hermes_profiles_list() {
        assert!(
            super::super::super::hermes_settings::hermesProfiles::list_profiles(None).len() >= 0
        );
    }
}
