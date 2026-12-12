//! Voice-pack management for the S20+ — MIOT service 14 ("Voice").
//!
//! Reverse-engineered from `libsweep_iot.so::MiCloudTcp::do_set_language_download`
//! and `wifi_app_server`'s `language_download_set_callback`:
//!
//!   * action (14,1) "download-voice": `in` is a list of `{piid,value}` string
//!     pairs — **piid 1 = language, piid 5 = url, piid 6 = md5**. The robot
//!     downloads the URL to `/data/mi_robot/language.tar.gz`, verifies the MD5,
//!     then installs and switches voice (`IOT_EVENT_SET_LANGUAGE`).
//!   * prop (14,3) "download-status" (read): 0 standby, 1 downloading,
//!     2 downloaded, 3 dl-failed, 4 installed, 5 install-failed.
//!   * prop (14,4) "download-progress" (read): percent.
//!
//! The URL must be reachable from the robot (cloud-free: host it on the LAN)
//! and its MD5 must match, or the robot reports dl-failed/install-failed.

use crate::core::capabilities::voice_pack_management::{
    VoicePackDownload, VoicePackManagementCapability,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::{ValetudoVoicePackOperationStatus, VoicePackOperationStatusType};

pub struct B108glVoicePack {
    transport: Transport,
}

impl B108glVoicePack {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl VoicePackManagementCapability for B108glVoicePack {
    /// Service 14 has no readable language property, but the firmware stores
    /// the active language as `LANGUAGE=<code>` in `/data/mi_robot/voice_config`
    /// (what it greps itself). Always return a value (empty if unreadable):
    /// the web UI treats the current language as a required field.
    async fn get_current_voice_language(&self) -> CapResult<Option<String>> {
        let lang = std::fs::read_to_string("/data/mi_robot/voice_config")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.trim().strip_prefix("LANGUAGE=").map(|v| v.trim().to_owned())
                })
            })
            .unwrap_or_default();
        Ok(Some(lang))
    }

    async fn download_voice_pack(&self, download: VoicePackDownload) -> CapResult {
        // piid 1 = language, piid 5 = url, piid 6 = md5. Only the url is
        // required; the firmware tolerates the others being absent.
        let mut params = Vec::new();
        if let Some(lang) = download.language.as_deref().filter(|s| !s.is_empty()) {
            params.push(json!({ "piid": 1, "value": lang }));
        }
        params.push(json!({ "piid": 5, "value": download.url }));
        if let Some(md5) = download.hash.as_deref().filter(|s| !s.is_empty()) {
            params.push(json!({ "piid": 6, "value": md5 }));
        }

        self.transport
            .action(14, 1, json!(params))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn get_voice_pack_operation_status(&self) -> CapResult<ValetudoVoicePackOperationStatus> {
        self.transport
            .get_properties(&[(14, 3), (14, 4)])
            .await
            .map_err(CapabilityError::msg)?;

        let status = self.transport.prop(14, 3).and_then(|v| v.as_i64()).unwrap_or(0);
        let progress = self.transport.prop(14, 4).and_then(|v| v.as_f64());

        // 0 standby, 1 downloading, 2 downloaded, 3 dl-failed, 4 installed,
        // 5 install-failed.
        let (type_, progress) = match status {
            1 => (VoicePackOperationStatusType::Downloading, progress),
            2 => (VoicePackOperationStatusType::Installing, None),
            3 | 5 => (VoicePackOperationStatusType::Error, None),
            // 0 standby, 4 installed, anything else: nothing in progress.
            _ => (VoicePackOperationStatusType::Idle, None),
        };
        Ok(ValetudoVoicePackOperationStatus::new(type_, progress))
    }
}
