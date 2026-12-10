//! `/_killswitch`: emergency stops that work without credentials.
//!
//! The only one is `/camera`, which shuts the camera stream down for good.
//! It exists only on robots with the duststreaming capability.

use super::http::{send_status, text};
use super::valetudo_router::RateLimit;
use crate::core::capabilities::duststreaming::DuststreamingCapability;
use crate::core::capabilities::CapabilityType;
use crate::core::ValetudoRobot;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use std::sync::Arc;
use std::time::Duration;

/// The routes below `/_killswitch`, or `None` when the robot has nothing to kill.
pub fn router(robot: &Arc<dyn ValetudoRobot>) -> Option<Router> {
    let capability = robot
        .core()
        .capability::<dyn DuststreamingCapability>(CapabilityType::Duststreaming)?;
    let limiter = Arc::new(RateLimit::new(Duration::from_secs(60), 5));
    Some(Router::new().route(
        "/camera",
        get(move || async move {
            if !limiter.allow() {
                return text(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Too many requests, please try again later.".into(),
                );
            }
            // Whether it worked or not, there is nothing more to do about it.
            let _ = capability.self_destruct().await;
            send_status(StatusCode::OK)
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Configuration;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;

    #[tokio::test]
    async fn robots_without_a_camera_have_no_killswitch() {
        let path = std::env::temp_dir().join(format!(
            "valetudo-rs-killswitch-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Arc::new(Configuration::load(path));
        let robot = MockValetudoRobot::create(config, Arc::new(ValetudoEventStore::new()));
        assert!(router(&robot).is_none());
    }
}
