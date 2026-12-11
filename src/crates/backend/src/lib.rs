//! valetudo-rs: a Rust port of the Valetudo backend.

pub mod config;
pub mod core;
pub mod event_handlers;
pub mod events;
pub mod linux_tools;
pub mod logger;
pub mod mdns;
pub mod mqtt;
pub mod network_advertisement;
pub mod network_connection_stabilizer;
pub mod ntp;
pub mod phoenix;
pub mod robots;
pub mod scheduler;
pub mod services;
pub mod ssdp;
pub mod tools;
pub mod updater;
pub mod valetudo_helper;
pub mod webserver;
pub mod zoo_ids;
