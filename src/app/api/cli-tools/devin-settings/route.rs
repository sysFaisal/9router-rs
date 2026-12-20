//! Port devin-settings GET (deteksi instalasi saja, sama JS).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
pub async fn get(_s: State<AppState>) -> Response {
    let inst = which("devin", npm_path_env()).await || exists(&jpath(&[".devin"]));
    if inst {
        Json(json!({"installed":true,"message":"Devin CLI detected. Make sure `devin auth login` has been run."})).into_response()
    } else {
        Json(json!({"installed":false,"message":"Devin CLI is not installed. Install it from https://cli.devin.ai and run `devin auth login`."})).into_response()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn cli_tools_devin_marker() {
        assert!(!super::jpath(&[".devin"]).as_os_str().is_empty());
    }
}
