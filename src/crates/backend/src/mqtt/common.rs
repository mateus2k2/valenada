//! Command payloads and units shared by the handles.

pub use rumqttc::QoS;

/// Payloads of command properties.
pub mod commands {
    pub const PERFORM: &str = "PERFORM";

    pub mod basic_control {
        pub const START: &str = "START";
        pub const STOP: &str = "STOP";
        pub const PAUSE: &str = "PAUSE";
        pub const HOME: &str = "HOME";
        pub const ALL: [&str; 4] = [START, STOP, PAUSE, HOME];
    }

    /// Only Home Assistant's vacuum entity sends this one.
    pub const HASS_LOCATE: &str = "LOCATE";

    pub mod switch {
        pub const ON: &str = "ON";
        pub const OFF: &str = "OFF";
        pub const ALL: [&str; 2] = [ON, OFF];
    }

    pub mod inc_dec {
        pub const INCREASE: &str = "INCREASE";
        pub const DECREASE: &str = "DECREASE";
        pub const ALL: [&str; 2] = [INCREASE, DECREASE];
    }
}

/// Units for `$unit` and Home Assistant's `unit_of_measurement`.
pub mod unit {
    pub const PERCENT: &str = "%";
    pub const AMOUNT: &str = "#";
    // The rest is not part of the Homie convention.
    pub const SECONDS: &str = "s";
    pub const MINUTES: &str = "min";
    pub const SQUARE_CENTIMETER: &str = "cm²";
    pub const DECIBEL_MILLIWATT: &str = "dBm";
}
