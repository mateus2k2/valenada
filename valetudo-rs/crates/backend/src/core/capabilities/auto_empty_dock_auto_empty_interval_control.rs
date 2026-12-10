//! How often the dock empties the robot's dustbin.

use valetudo_types::core::AutoEmptyDockAutoEmptyInterval;

super::selection_capability!(
    AutoEmptyDockAutoEmptyIntervalControlCapability for AutoEmptyDockAutoEmptyIntervalControl via "AutoEmptyDockAutoEmptyIntervalControlCapabilityRouter",
    "interval": AutoEmptyDockAutoEmptyInterval => get_interval, set_interval,
    properties { "supportedIntervals": [] }
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get, put};
    use crate::core::capabilities::{CapResult, CapabilityError};
    use axum::http::StatusCode;
    use std::sync::{Arc, Mutex};

    struct Fake(Mutex<AutoEmptyDockAutoEmptyInterval>);

    #[async_trait::async_trait]
    impl AutoEmptyDockAutoEmptyIntervalControlCapability for Fake {
        async fn get_interval(&self) -> CapResult<AutoEmptyDockAutoEmptyInterval> {
            Ok(*self.0.lock().unwrap())
        }
        async fn set_interval(&self, value: AutoEmptyDockAutoEmptyInterval) -> CapResult {
            if value == AutoEmptyDockAutoEmptyInterval::Off {
                return Err(CapabilityError::msg("cannot turn it off"));
            }
            *self.0.lock().unwrap() = value;
            Ok(())
        }
    }

    #[tokio::test]
    async fn reads_and_writes_the_value() {
        let cap = register(Arc::new(Fake(Mutex::new(
            AutoEmptyDockAutoEmptyInterval::Normal,
        ))));
        assert_eq!(
            get(&cap, "/").await,
            (StatusCode::OK, r#"{"interval":"normal"}"#.into())
        );
        assert_eq!(
            get(&cap, "/properties").await,
            (StatusCode::OK, r#"{"supportedIntervals":[]}"#.into())
        );
        assert_eq!(
            put(&cap, "/", r#"{"interval":"frequent"}"#).await,
            (StatusCode::OK, "OK".into())
        );
        assert_eq!(get(&cap, "/").await.1, r#"{"interval":"frequent"}"#);
        for bad in [
            r#"{"interval":"hourly"}"#,
            r#"{"interval":""}"#,
            r#"{"mode":"normal"}"#,
        ] {
            assert_eq!(
                put(&cap, "/", bad).await,
                (StatusCode::BAD_REQUEST, "Bad Request".into()),
                "{bad}"
            );
        }
        assert_eq!(
            put(&cap, "/", r#"{"interval":"off"}"#).await,
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                r#""cannot turn it off""#.into()
            )
        );
    }
}
