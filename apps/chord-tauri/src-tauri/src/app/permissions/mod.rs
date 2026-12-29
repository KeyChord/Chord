#![allow(unused)]
mod app;
pub use app::*;
#[cfg(target_os = "macos")]
mod accessibility;
#[cfg(target_os = "macos")]
pub use accessibility::must_be_added_by_hand;
mod permissions;
pub use permissions::*;

#[cfg(not(target_os = "macos"))]
pub fn must_be_added_by_hand() -> bool {
    false
}
