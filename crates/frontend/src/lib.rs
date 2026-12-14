pub mod shared;

use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[component]
pub fn App() -> impl IntoView {
    view! { <main>"9Router Leptos WASM scaffold"</main> }
}

#[wasm_bindgen(start)]
pub fn main() {
    mount_to_body(App);
}
