//! Production models and keyboard entry point, with action execution and Tauri services simulated.
#![allow(dead_code, unused_imports)]
#[macro_export]
macro_rules! define_observable {
    ($($tokens:tt)*) => {};
}
#[path = "../../src/models/activation_keys.rs"]
mod activation_keys;
#[path = "../../src/models/chord_command.rs"]
mod chord_command;
#[path = "../../src/models/chord_escape.rs"]
mod chord_escape;
#[path = "../../src/models/chord_keyboard_event.rs"]
mod chord_keyboard_event;
#[path = "../../src/models/chord_layout.rs"]
mod chord_layout;
#[path = "../../src/models/chord_macros.rs"]
mod chord_macros;
#[path = "../../src/models/instant_mode_modifier.rs"]
mod instant_mode_modifier;
#[path = "../../src/models/key.rs"]
mod key;
#[path = "../../src/models/keyboard_state.rs"]
mod keyboard_state;
mod models {
    pub(crate) use crate::keyboard_state::PhysicalKeyboard;
    pub use crate::{
        activation_keys::*, chord_command::*, chord_escape::*, chord_keyboard_event::*,
        chord_layout::*, chord_macros::*, instant_mode_modifier::*, key::*,
    };
    include!(concat!(env!("OUT_DIR"), "/models.rs"));
}
pub use models::*;
#[path = "../../src/state/observables/chord_input.rs"]
mod chord_input;
mod state {
    pub struct KeyboardObservable;
    pub use crate::chord_input::*;
}
#[cfg(test)]
mod entry;
#[path = "../../src/app/chord_mode_manager/instant_mode.rs"]
mod instant_mode;
#[path = "../../src/app/chord_mode_manager/session_keys.rs"]
mod session_keys;

#[cfg(test)]
mod app {
    pub mod keyboard {
        pub struct AppKeyboard;
        impl AppKeyboard {
            pub fn get_caps_lock() -> anyhow::Result<bool> {
                Ok(false)
            }
        }
    }
}
