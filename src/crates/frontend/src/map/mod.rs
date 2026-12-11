//! The map: rasterising layers, colouring segments, view transform, gestures,
//! the structures of the map editors and (wasm only) the canvas components
//! and map pages.

pub mod client_structures;
pub mod colors;
pub mod edit_logic;
pub mod gestures;
pub mod help;
pub mod layers;
pub mod path;
pub mod shapes;
pub mod structures;
pub mod transform;
pub mod zones;

#[cfg(target_arch = "wasm32")]
pub mod canvas;
#[cfg(target_arch = "wasm32")]
pub mod coverage_map;
#[cfg(target_arch = "wasm32")]
pub mod edit_map;
#[cfg(target_arch = "wasm32")]
pub mod live_map;
#[cfg(target_arch = "wasm32")]
pub mod render;
#[cfg(target_arch = "wasm32")]
pub mod spectator_map;
