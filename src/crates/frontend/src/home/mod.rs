//! The home page: live map plus the robot controls.

pub mod integration_help;
pub mod logic;
pub mod obstacles;

#[cfg(target_arch = "wasm32")]
mod controls;
#[cfg(target_arch = "wasm32")]
pub mod map_extras;
#[cfg(target_arch = "wasm32")]
mod page;

#[cfg(target_arch = "wasm32")]
pub use controls::ControlsBody;
#[cfg(target_arch = "wasm32")]
pub use page::HomePage;
