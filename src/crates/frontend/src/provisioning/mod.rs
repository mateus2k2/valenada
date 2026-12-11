//! The Wi-Fi provisioning page shown instead of the app while the robot is
//! not connected to a network (`ProvisioningPage.tsx`).

pub mod logic;

#[cfg(target_arch = "wasm32")]
mod page;

#[cfg(target_arch = "wasm32")]
pub use page::ProvisioningPage;
