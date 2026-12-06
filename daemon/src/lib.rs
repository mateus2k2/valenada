//! b108gl-local: scoped, low-RAM local control for the Xiaomi S20+
//! (xiaomi.vacuum.b108gl), compatible with Valetudo's frontend/MQTT conventions.
//!
//! Transport (confirmed on-device 2026-12-03): the robot's `miio_client`
//! (mbedtls) dials the Xiaomi cloud on TCP :443; an LD_PRELOAD `connect()` shim
//! plus `/etc/hosts` redirect that to `127.0.0.1:443`. We terminate that TLS and
//! speak the classic miio `0x2131` JSON-RPC protocol as the "cloud".

pub mod camera;
pub mod codec;
pub mod daemon;
pub mod framing;
pub mod jpeg;
pub mod mqtt;
