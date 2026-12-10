//! Starts and stops the dock's mop cleaning.

super::action_capability!(
    MopDockCleanManualTriggerCapability for MopDockCleanManualTrigger via "MopDockCleanManualTriggerCapabilityRouter",
    { "start" => start_cleaning, "stop" => stop_cleaning }
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get, put};
    use crate::core::capabilities::{CapResult, CapabilityError};
    use axum::http::StatusCode;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct Fake(AtomicBool);

    #[async_trait::async_trait]
    impl MopDockCleanManualTriggerCapability for Fake {
        async fn start_cleaning(&self) -> CapResult {
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        async fn stop_cleaning(&self) -> CapResult {
            Err(CapabilityError::Firmware("busy".into()))
        }
    }

    #[tokio::test]
    async fn dispatches_on_the_action() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(
            get(&cap, "/properties").await,
            (StatusCode::OK, "{}".into())
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"start"}"#).await,
            (StatusCode::OK, "OK".into())
        );
        assert!(fake.0.load(Ordering::Relaxed));
        assert_eq!(
            put(&cap, "/", r#"{"action":"stop"}"#).await,
            (StatusCode::INTERNAL_SERVER_ERROR, r#""busy""#.into())
        );
        for bad in [
            r#"{"action":"pause"}"#,
            r#"{"action":1}"#,
            r#"{"x":1}"#,
            "{}",
            "",
        ] {
            assert_eq!(
                put(&cap, "/", bad).await.0,
                StatusCode::BAD_REQUEST,
                "{bad}"
            );
        }
    }
}
