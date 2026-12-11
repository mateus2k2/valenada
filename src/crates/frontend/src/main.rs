//! Entry point: mounts the app. On the host this binary does nothing; it
//! only exists so that `cargo test` works without a wasm toolchain.

#[cfg(target_arch = "wasm32")]
fn main() {
    leptos::mount::mount_to_body(valetudo_frontend::app::App);
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {}
