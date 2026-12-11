//! Home Assistant MQTT autodiscovery: components, the anchors that feed them
//! values, and the controller that publishes for them.

pub mod anchor;
pub mod component;
pub mod controller;
pub mod inline;
pub mod vacuum;

pub use anchor::{anchor_id, reference_id, HassAnchor, HassAnchorProvider, Template};
pub use component::HassComponent;
pub use controller::HassController;
pub use inline::{inline, InlineOptions};

/// The entity platforms used in discovery topics.
pub mod component_type {
    pub const BINARY_SENSOR: &str = "binary_sensor";
    pub const BUTTON: &str = "button";
    pub const CAMERA: &str = "camera";
    pub const NUMBER: &str = "number";
    pub const SELECT: &str = "select";
    pub const SENSOR: &str = "sensor";
    pub const SWITCH: &str = "switch";
    pub const VACUUM: &str = "vacuum";
}

pub mod device_class {
    pub const AREA: &str = "area";
    pub const BATTERY: &str = "battery";
    pub const DURATION: &str = "duration";
    pub const SIGNAL_STRENGTH: &str = "signal_strength";
}

pub mod entity_category {
    pub const CONFIG: &str = "config";
    pub const DIAGNOSTIC: &str = "diagnostic";
}

pub mod state_class {
    pub const MEASUREMENT: &str = "measurement";
    pub const TOTAL_INCREASING: &str = "total_increasing";
}
