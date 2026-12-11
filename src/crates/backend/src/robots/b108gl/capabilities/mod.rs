//! Capability implementations for the S20+.

pub mod basic_control;
pub mod carpet;
pub mod childlock;
pub mod consumables;
pub mod fan;
pub mod locate;
pub mod manualcontrol;
pub mod operationmode;
pub mod rename;
pub mod restrictions;
pub mod segment_edit;
pub mod segmentation;
pub mod statistics;
pub mod volume;
pub mod water;

pub use basic_control::B108glBasicControl;
pub use carpet::B108glCarpetMode;
pub use childlock::B108glKeyLock;
pub use consumables::B108glConsumables;
pub use fan::B108glFanSpeed;
pub use locate::B108glLocate;
pub use manualcontrol::B108glManualControl;
pub use operationmode::B108glOperationMode;
pub use rename::B108glMapSegmentRename;
pub use restrictions::B108glVirtualRestrictions;
pub use segment_edit::B108glMapSegmentEdit;
pub use segmentation::B108glMapSegmentation;
pub use statistics::B108glCurrentStatistics;
pub use volume::B108glSpeakerVolume;
pub use water::B108glWaterUsage;
