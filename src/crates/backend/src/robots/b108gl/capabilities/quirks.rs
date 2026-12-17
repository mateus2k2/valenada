//! Vendor-specific tunables for the S20+, exposed as Valetudo "quirks" (generic
//! labelled settings the UI renders without needing a dedicated capability).
//! Each quirk is one MIOT property. Settings that already have a real capability
//! (carpet boost → CarpetModeControl siid6/piid6, carpet-cleaning-method →
//! CarpetSensorModeControl siid2/piid20) are intentionally NOT duplicated here.

use crate::core::capabilities::quirks::{Quirk, QuirksCapability};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

/// A boolean MIOT property presented as a two-option quirk ("enabled"/"disabled").
struct BoolQuirk {
    transport: Transport,
    siid: i64,
    piid: i64,
    id: &'static str,
    title: &'static str,
    description: &'static str,
}

const ENABLED: &str = "enabled";
const DISABLED: &str = "disabled";

#[async_trait::async_trait]
impl Quirk for BoolQuirk {
    fn id(&self) -> &str {
        self.id
    }
    fn options(&self) -> Vec<String> {
        vec![ENABLED.to_owned(), DISABLED.to_owned()]
    }
    fn title(&self) -> &str {
        self.title
    }
    fn description(&self) -> &str {
        self.description
    }
    async fn get(&self) -> CapResult<String> {
        self.transport
            .get_properties(&[(self.siid, self.piid)])
            .await
            .map_err(CapabilityError::msg)?;
        // The firmware may report the bool as a JSON bool or as 0/1.
        let on = match self.transport.prop(self.siid, self.piid) {
            Some(v) => v.as_bool().unwrap_or_else(|| v.as_i64().unwrap_or(0) != 0),
            None => return Err(CapabilityError::msg("property unavailable")),
        };
        Ok(if on { ENABLED } else { DISABLED }.to_owned())
    }
    async fn set(&self, value: &str) -> CapResult {
        let on = value == ENABLED;
        self.transport
            .set_property(self.siid, self.piid, json!(on))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}

/// An enum MIOT property: each option label maps to a raw integer value.
struct EnumQuirk {
    transport: Transport,
    siid: i64,
    piid: i64,
    id: &'static str,
    title: &'static str,
    description: &'static str,
    /// (label, raw value), in display order. The first is the fallback.
    variants: &'static [(&'static str, i64)],
}

#[async_trait::async_trait]
impl Quirk for EnumQuirk {
    fn id(&self) -> &str {
        self.id
    }
    fn options(&self) -> Vec<String> {
        self.variants.iter().map(|(l, _)| (*l).to_owned()).collect()
    }
    fn title(&self) -> &str {
        self.title
    }
    fn description(&self) -> &str {
        self.description
    }
    async fn get(&self) -> CapResult<String> {
        self.transport
            .get_properties(&[(self.siid, self.piid)])
            .await
            .map_err(CapabilityError::msg)?;
        let raw = self
            .transport
            .prop_i64(self.siid, self.piid)
            .ok_or_else(|| CapabilityError::msg("property unavailable"))?;
        let label = self
            .variants
            .iter()
            .find(|(_, v)| *v == raw)
            .map(|(l, _)| *l)
            .unwrap_or(self.variants[0].0);
        Ok(label.to_owned())
    }
    async fn set(&self, value: &str) -> CapResult {
        let raw = self
            .variants
            .iter()
            .find(|(l, _)| *l == value)
            .map(|(_, v)| *v)
            .ok_or_else(|| CapabilityError::msg(format!("unknown option {value}")))?;
        self.transport
            .set_property(self.siid, self.piid, json!(raw))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}

pub struct B108glQuirks {
    quirks: Vec<Arc<dyn Quirk>>,
}

impl B108glQuirks {
    pub fn new(transport: Transport) -> Arc<Self> {
        let t = || transport.clone();
        let quirks: Vec<Arc<dyn Quirk>> = vec![
            // Number of passes per area (siid2/piid7 clean-times: 1 or 2).
            Arc::new(EnumQuirk {
                transport: t(),
                siid: 2,
                piid: 7,
                id: "cleaning-passes",
                title: "Cleaning passes",
                description: "How many times the robot goes over each area in a cleanup.",
                variants: &[("1", 1), ("2", 2)],
            }),
            // Edge tail-swing sweep (siid2/piid17 edge-swing-tail-sweep: bool).
            Arc::new(BoolQuirk {
                transport: t(),
                siid: 2,
                piid: 17,
                id: "edge-tail-swing",
                title: "Edge tail-swing",
                description: "Swing the side brush out along walls for better edge coverage.",
            }),
            // Edge sweep frequency (siid2/piid18: 1 = every 7th cleanup, 2 = every cleanup).
            Arc::new(EnumQuirk {
                transport: t(),
                siid: 2,
                piid: 18,
                id: "edge-sweep-frequency",
                title: "Edge sweep frequency",
                description: "How often the dedicated edge-cleaning pass runs.",
                variants: &[("every_cleanup", 2), ("every_7th_cleanup", 1)],
            }),
            // Carpet detection (siid2/piid21 carpet-discriminate: bool). Gates the
            // carpet-boost / carpet-sensor behaviour.
            Arc::new(BoolQuirk {
                transport: t(),
                siid: 2,
                piid: 21,
                id: "carpet-detection",
                title: "Carpet detection",
                description: "Detect carpet so carpet boost and carpet handling can react to it.",
            }),
            // Resume after charging (siid6/piid11 sweep-break-switch: bool).
            Arc::new(BoolQuirk {
                transport: transport.clone(),
                siid: 6,
                piid: 11,
                id: "resume-after-charge",
                title: "Resume after charging",
                description: "If the robot pauses a clean to recharge, continue it after charging.",
            }),
        ];
        Arc::new(Self { quirks })
    }
}

#[async_trait::async_trait]
impl QuirksCapability for B108glQuirks {
    fn quirks(&self) -> &[Arc<dyn Quirk>] {
        &self.quirks
    }
}
