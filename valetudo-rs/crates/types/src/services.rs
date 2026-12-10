//! States of the services around the robot: NTP client and updater.

use crate::state::string_enum;
use crate::MetaData;
use serde::{Deserialize, Serialize};

string_enum!(
    /// Why a time sync failed.
    NtpClientErrorType {
        Unknown => "unknown",
        Transient => "transient",
        NameResolution => "name_resolution",
        Connection => "connection",
        Persisting => "persisting",
    }
);

/// What every NTP client state carries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NtpClientStateCommon {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    /// When the state was entered, as an ISO 8601 timestamp.
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class")]
pub enum NtpClientState {
    #[serde(rename = "ValetudoNTPClientDisabledState")]
    Disabled {
        #[serde(flatten)]
        common: NtpClientStateCommon,
    },
    /// Enabled, but no sync was attempted yet.
    #[serde(rename = "ValetudoNTPClientEnabledState")]
    Enabled {
        #[serde(flatten)]
        common: NtpClientStateCommon,
    },
    #[serde(rename = "ValetudoNTPClientErrorState")]
    Error {
        #[serde(flatten)]
        common: NtpClientStateCommon,
        #[serde(rename = "type")]
        type_: NtpClientErrorType,
        message: String,
    },
    #[serde(rename = "ValetudoNTPClientSyncedState")]
    Synced {
        #[serde(flatten)]
        common: NtpClientStateCommon,
        /// Milliseconds the clock was off by before the sync.
        offset: i64,
    },
}

/// The body of `GET /api/v2/ntpclient/status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NtpClientStatus {
    pub state: NtpClientState,
    #[serde(rename = "robotTime")]
    pub robot_time: String,
}

/// The NTP client section of the configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NtpClientConfig {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
    /// Milliseconds between two syncs.
    pub interval: u64,
    /// Milliseconds to wait for the server's answer.
    pub timeout: u64,
}

string_enum!(
    /// Why an update step failed.
    UpdaterErrorType {
        Unknown => "unknown",
        NotEmbedded => "not_embedded",
        NotDocked => "not_docked",
        NotWritable => "not_writable",
        NotEnoughSpace => "not_enough_space",
        DownloadFailed => "download_failed",
        NoRelease => "no_release",
        NoMatchingBinary => "no_matching_binary",
        InvalidChecksum => "invalid_checksum",
    }
);

/// What every updater state carries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdaterStateCommon {
    /// Holds `progress` (percent) while downloading.
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub timestamp: String,
    /// Whether a step started from this state is still running.
    #[serde(default)]
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class")]
pub enum UpdaterState {
    #[serde(rename = "ValetudoUpdaterIdleState")]
    Idle {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        #[serde(rename = "currentVersion")]
        current_version: String,
    },
    #[serde(rename = "ValetudoUpdaterErrorState")]
    Error {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        /// Absent for errors the updater did not classify.
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        type_: Option<UpdaterErrorType>,
        message: String,
    },
    /// An update was found and waits for the user to start the download.
    #[serde(rename = "ValetudoUpdaterApprovalPendingState")]
    ApprovalPending {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        version: String,
        #[serde(rename = "releaseTimestamp")]
        release_timestamp: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        changelog: Option<String>,
        #[serde(rename = "downloadUrl")]
        download_url: String,
        #[serde(rename = "expectedHash")]
        expected_hash: String,
        #[serde(rename = "downloadPath")]
        download_path: String,
    },
    #[serde(rename = "ValetudoUpdaterDownloadingState")]
    Downloading {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        version: String,
        #[serde(rename = "releaseTimestamp")]
        release_timestamp: Option<String>,
        #[serde(rename = "downloadUrl")]
        download_url: String,
        #[serde(rename = "expectedHash")]
        expected_hash: String,
        #[serde(rename = "downloadPath")]
        download_path: String,
    },
    /// The update is downloaded and verified and waits to be applied.
    #[serde(rename = "ValetudoUpdaterApplyPendingState")]
    ApplyPending {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        version: String,
        #[serde(rename = "releaseTimestamp")]
        release_timestamp: Option<String>,
        #[serde(rename = "downloadPath")]
        download_path: String,
        #[serde(rename = "downloadPathFd")]
        download_path_fd: i32,
    },
    #[serde(rename = "ValetudoUpdaterDisabledState")]
    Disabled {
        #[serde(flatten)]
        common: UpdaterStateCommon,
    },
    #[serde(rename = "ValetudoUpdaterNoUpdateRequiredState")]
    NoUpdateRequired {
        #[serde(flatten)]
        common: UpdaterStateCommon,
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        changelog: Option<String>,
    },
}

impl UpdaterState {
    pub fn common(&self) -> &UpdaterStateCommon {
        match self {
            Self::Idle { common, .. }
            | Self::Error { common, .. }
            | Self::ApprovalPending { common, .. }
            | Self::Downloading { common, .. }
            | Self::ApplyPending { common, .. }
            | Self::Disabled { common }
            | Self::NoUpdateRequired { common, .. } => common,
        }
    }

    pub fn common_mut(&mut self) -> &mut UpdaterStateCommon {
        match self {
            Self::Idle { common, .. }
            | Self::Error { common, .. }
            | Self::ApprovalPending { common, .. }
            | Self::Downloading { common, .. }
            | Self::ApplyPending { common, .. }
            | Self::Disabled { common }
            | Self::NoUpdateRequired { common, .. } => common,
        }
    }
}

/// The body of `GET` and `PUT /api/v2/updater/config`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdaterConfig {
    #[serde(rename = "updateProvider")]
    pub update_provider: String,
}

/// The body of `GET` and `PUT /api/v2/networkadvertisement/config`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetworkAdvertisementConfig {
    pub enabled: bool,
}

/// The body of `GET /api/v2/networkadvertisement/properties`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetworkAdvertisementProperties {
    pub port: u16,
    #[serde(rename = "zeroconfHostname")]
    pub zeroconf_hostname: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn common() -> NtpClientStateCommon {
        NtpClientStateCommon {
            meta_data: MetaData::new(),
            timestamp: "2026-01-02T03:04:05.006Z".into(),
        }
    }

    #[test]
    fn ntp_states_serialize_like_the_original() {
        let synced = NtpClientState::Synced {
            common: common(),
            offset: -12,
        };
        let text = serde_json::to_string(&synced).unwrap();
        assert_eq!(
            text,
            r#"{"__class":"ValetudoNTPClientSyncedState","metaData":{},"timestamp":"2026-01-02T03:04:05.006Z","offset":-12}"#
        );
        assert_eq!(
            serde_json::from_str::<NtpClientState>(&text).unwrap(),
            synced
        );

        let error = NtpClientState::Error {
            common: common(),
            type_: NtpClientErrorType::NameResolution,
            message: "getaddrinfo ENOTFOUND x".into(),
        };
        assert_eq!(
            serde_json::to_string(&error).unwrap(),
            r#"{"__class":"ValetudoNTPClientErrorState","metaData":{},"timestamp":"2026-01-02T03:04:05.006Z","type":"name_resolution","message":"getaddrinfo ENOTFOUND x"}"#
        );
    }

    #[test]
    fn updater_states_serialize_like_the_original() {
        let common = UpdaterStateCommon {
            meta_data: MetaData::new(),
            timestamp: "t".into(),
            busy: false,
        };
        let idle = UpdaterState::Idle {
            common: common.clone(),
            current_version: "2026.10.0".into(),
        };
        let text = serde_json::to_string(&idle).unwrap();
        assert_eq!(
            text,
            r#"{"__class":"ValetudoUpdaterIdleState","metaData":{},"timestamp":"t","busy":false,"currentVersion":"2026.10.0"}"#
        );
        assert_eq!(serde_json::from_str::<UpdaterState>(&text).unwrap(), idle);

        let unclassified = UpdaterState::Error {
            common: common.clone(),
            type_: None,
            message: "boom".into(),
        };
        assert_eq!(
            serde_json::to_string(&unclassified).unwrap(),
            r#"{"__class":"ValetudoUpdaterErrorState","metaData":{},"timestamp":"t","busy":false,"message":"boom"}"#
        );

        let mut pending = UpdaterState::ApplyPending {
            common,
            version: "2026.11.0".into(),
            release_timestamp: Some("2026-11-01T00:00:00.000Z".into()),
            download_path: "/tmp/x".into(),
            download_path_fd: 21,
        };
        pending.common_mut().busy = true;
        assert!(pending.common().busy);
        assert_eq!(
            serde_json::to_string(&pending).unwrap(),
            r#"{"__class":"ValetudoUpdaterApplyPendingState","metaData":{},"timestamp":"t","busy":true,"version":"2026.11.0","releaseTimestamp":"2026-11-01T00:00:00.000Z","downloadPath":"/tmp/x","downloadPathFd":21}"#
        );
    }
}
