// ponytail: integrasi router dilakukan koordinator di lib.rs (`pub mod pages;` + route
// `/` -> LandingPage, `/login` -> LoginPage, `/callback` -> CallbackPage).
pub mod callback;
pub mod dashboard;
pub mod landing;
pub mod login;

pub use callback::CallbackPage;
pub use landing::LandingPage;
pub use login::LoginPage;
