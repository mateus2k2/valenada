//! The updater: finds a newer release, downloads and verifies it, and puts
//! it in the place of the running binary. Each step is started by the user.
//!
//! States: idle → (check) → approval pending → (download) → downloading →
//! apply pending → (apply) → restart. A check may also end in "no update
//! required", and any step in an error.

pub mod http;
pub mod provider;
pub mod steps;
pub mod utils;

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::linux_tools::{self, DiskSpaceInfo};
use crate::phoenix::{rebirth_reasons, PhoenixManager};
use crate::{log_error, log_warn, tools};
use http::HttpClient;
use provider::{NullUpdateProvider, UpdateProvider};
use serde_json::{Map, Value as Json};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use steps::common;
use tokio::task::JoinHandle;
use valetudo_types::services::{UpdaterErrorType, UpdaterState};

/// How long a verified download waits for the user before it is discarded.
const CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Why a step failed. `type_` is absent for failures the updater did not
/// expect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdaterError {
    pub type_: Option<UpdaterErrorType>,
    pub message: String,
}

impl UpdaterError {
    pub fn new(type_: UpdaterErrorType, message: impl Into<String>) -> Self {
        Self {
            type_: Some(type_),
            message: message.into(),
        }
    }

    pub fn unclassified(message: impl Into<String>) -> Self {
        Self {
            type_: None,
            message: message.into(),
        }
    }

    fn into_state(self) -> UpdaterState {
        UpdaterState::Error {
            common: common(),
            type_: self.type_,
            message: self.message,
        }
    }
}

/// Brings the new binary to life once it is in place.
pub trait Restarter: Send + Sync {
    fn restart(&self, previous_version: &str, new_version: &str);
}

/// Flushes the file systems, then has the process reborn, or reboots the
/// robot where that is impossible.
pub struct SystemRestarter {
    pub phoenix: Arc<PhoenixManager>,
}

impl Restarter for SystemRestarter {
    fn restart(&self, previous_version: &str, new_version: &str) {
        let _ = std::process::Command::new("sync").status();
        if self.phoenix.can_reincarnate() {
            let mut meta = Map::new();
            meta.insert("previousVersion".into(), previous_version.into());
            meta.insert("newVersion".into(), new_version.into());
            self.phoenix.do_rebirth(rebirth_reasons::UPDATED, meta);
        } else {
            let _ = std::process::Command::new("reboot").status();
        }
    }
}

/// Tells size and free space of the file system holding a path.
pub type DiskSpaceProbe = Arc<dyn Fn(&Path) -> Option<DiskSpaceInfo> + Send + Sync>;
/// Tells whether this process may write to a path.
pub type WritableProbe = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// The host as the updater sees it. Everything that touches the system goes
/// through here, so that tests can point it at a scratch directory.
pub struct UpdaterEnvironment {
    /// The binary an update replaces.
    pub binary_path: PathBuf,
    pub tmp_dir: PathBuf,
    pub shm_dir: PathBuf,
    pub http: Arc<dyn HttpClient>,
    pub restarter: Arc<dyn Restarter>,
    pub disk_space: DiskSpaceProbe,
    pub is_writable: WritableProbe,
    pub lowmem: bool,
    /// The architecture part of release binary names, if this one has builds.
    pub arch: Option<&'static str>,
}

impl UpdaterEnvironment {
    /// The real host: the running binary, `df`, HTTPS, and a real restart.
    pub fn system(phoenix: Arc<PhoenixManager>) -> Self {
        Self {
            binary_path: std::env::args_os()
                .next()
                .map(PathBuf::from)
                .unwrap_or_default(),
            tmp_dir: std::env::temp_dir(),
            shm_dir: PathBuf::from("/dev/shm"),
            http: http::system_client(),
            restarter: Arc::new(SystemRestarter { phoenix }),
            disk_space: Arc::new(linux_tools::disk_space_info),
            is_writable: Arc::new(utils::is_writable),
            lowmem: tools::is_lowmem_host(),
            arch: match std::env::consts::ARCH {
                "arm" => Some("armv7"),
                "aarch64" => Some("aarch64"),
                _ => None,
            },
        }
    }
}

struct PendingDownload {
    path: PathBuf,
    file: File,
}

struct Inner {
    state: UpdaterState,
    provider: Arc<dyn UpdateProvider>,
    /// A verified download waiting to be applied.
    download: Option<PendingDownload>,
    cleanup_timeout: Option<JoinHandle<()>>,
}

pub struct Updater {
    config: Arc<Configuration>,
    robot: Arc<dyn ValetudoRobot>,
    env: UpdaterEnvironment,
    inner: Mutex<Inner>,
}

impl Updater {
    pub fn new(
        config: Arc<Configuration>,
        robot: Arc<dyn ValetudoRobot>,
        env: UpdaterEnvironment,
    ) -> Arc<Self> {
        let updater = Arc::new(Self {
            config: config.clone(),
            robot,
            env,
            inner: Mutex::new(Inner {
                state: UpdaterState::Disabled { common: common() },
                provider: Arc::new(NullUpdateProvider),
                download: None,
                cleanup_timeout: None,
            }),
        });
        let weak = Arc::downgrade(&updater);
        config.on_update(move |key| {
            if key == "updater" {
                if let Some(updater) = weak.upgrade() {
                    updater.reconfigure();
                }
            }
        });
        updater.reconfigure();
        updater
    }

    pub fn state(&self) -> UpdaterState {
        self.inner.lock().unwrap().state.clone()
    }

    fn set_state(&self, state: UpdaterState) {
        self.inner.lock().unwrap().state = state;
    }

    fn idle_state(provider: &Arc<dyn UpdateProvider>) -> UpdaterState {
        UpdaterState::Idle {
            common: common(),
            current_version: provider.current_version(),
        }
    }

    /// Discards a pending download, if there is one, and returns to idle.
    fn cleanup(inner: &mut Inner) {
        if let Some(download) = inner.download.take() {
            drop(download.file);
            let _ = std::fs::remove_file(&download.path);
            inner.state = Self::idle_state(&inner.provider);
        }
    }

    /// Applies the configuration: picks the update provider and starts over
    /// from idle (or disabled), dropping any pending download.
    pub fn reconfigure(&self) {
        let updater_config = self.config.get("updater");
        let provider_type = updater_config
            .get("updateProvider")
            .and_then(|p| p.get("type"))
            .and_then(Json::as_str)
            .unwrap_or("undefined");
        let mut inner = self.inner.lock().unwrap();
        if let Some(timeout) = inner.cleanup_timeout.take() {
            timeout.abort();
        }
        Self::cleanup(&mut inner);
        inner.provider = provider::provider_for(provider_type, self.env.http.clone())
            .unwrap_or_else(|| {
                log_error!("Invalid UpdateProvider {provider_type}");
                Arc::new(NullUpdateProvider)
            });
        inner.state = if updater_config.get("enabled") == Some(&Json::Bool(true)) {
            Self::idle_state(&inner.provider)
        } else {
            UpdaterState::Disabled { common: common() }
        };
    }

    /// Starts looking for an update. With `force`, the newest release counts
    /// as an update even if it is the running version.
    pub fn trigger_check(self: &Arc<Self>, force: bool) -> Result<(), String> {
        let provider = {
            let mut inner = self.inner.lock().unwrap();
            if !matches!(
                inner.state,
                UpdaterState::Idle { .. }
                    | UpdaterState::Error { .. }
                    | UpdaterState::NoUpdateRequired { .. }
            ) {
                return Err(
                    "Updates can only be started when the updaters state is idle or error".into(),
                );
            }
            inner.state.common_mut().busy = true;
            inner.provider.clone()
        };
        let updater = self.clone();
        tokio::spawn(async move {
            let embedded = updater.config.get("embedded") == Json::Bool(true);
            let result =
                steps::check(embedded, force, &updater.robot, &provider, &updater.env).await;
            updater.set_state(result.unwrap_or_else(UpdaterError::into_state));
        });
        Ok(())
    }

    /// Starts downloading the update that waits for approval.
    pub fn trigger_download(self: &Arc<Self>) -> Result<(), String> {
        let (url, path, expected_hash, version, release_timestamp) = {
            let mut inner = self.inner.lock().unwrap();
            let UpdaterState::ApprovalPending {
                version,
                release_timestamp,
                download_url,
                expected_hash,
                download_path,
                ..
            } = inner.state.clone()
            else {
                return Err("Downloads can only be started when there's pending approval".into());
            };
            let mut common = common();
            common.busy = true;
            inner.state = UpdaterState::Downloading {
                common,
                version: version.clone(),
                release_timestamp: release_timestamp.clone(),
                download_url: download_url.clone(),
                expected_hash: expected_hash.clone(),
                download_path: download_path.clone(),
            };
            (
                download_url,
                PathBuf::from(download_path),
                expected_hash,
                version,
                release_timestamp,
            )
        };

        let updater = self.clone();
        tokio::spawn(async move {
            let (worker, target) = (updater.clone(), path.clone());
            let result = tokio::task::spawn_blocking(move || {
                steps::download(
                    &*worker.env.http,
                    &url,
                    &target,
                    &expected_hash,
                    &|percent| {
                        let mut inner = worker.inner.lock().unwrap();
                        if let UpdaterState::Downloading { common, .. } = &mut inner.state {
                            common.meta_data.insert("progress".into(), percent.into());
                        }
                    },
                )
            })
            .await
            .unwrap_or_else(|e| Err(UpdaterError::unclassified(e.to_string())));

            let mut inner = updater.inner.lock().unwrap();
            match result {
                Ok(file) => {
                    inner.state = UpdaterState::ApplyPending {
                        common: common(),
                        version,
                        release_timestamp,
                        download_path: path.display().to_string(),
                        download_path_fd: file.as_raw_fd(),
                    };
                    inner.download = Some(PendingDownload { path, file });
                    let waiting = Arc::downgrade(&updater);
                    inner.cleanup_timeout = Some(tokio::spawn(async move {
                        tokio::time::sleep(CONFIRMATION_TIMEOUT).await;
                        if let Some(updater) = waiting.upgrade() {
                            log_warn!("Updater: User confirmation timeout.");
                            Self::cleanup(&mut updater.inner.lock().unwrap());
                        }
                    }));
                }
                Err(e) => inner.state = e.into_state(),
            }
        });
        Ok(())
    }

    /// Starts replacing the binary with the verified download and
    /// restarting into it.
    pub fn trigger_apply(self: &Arc<Self>) -> Result<(), String> {
        let (mut download, new_version) = {
            let mut inner = self.inner.lock().unwrap();
            let UpdaterState::ApplyPending { version, .. } = &inner.state else {
                return Err("Can only apply if there's finalization pending".into());
            };
            let version = version.clone();
            let Some(download) = inner.download.take() else {
                return Err("Can only apply if there's finalization pending".into());
            };
            inner.state.common_mut().busy = true;
            (download, version)
        };
        let updater = self.clone();
        tokio::spawn(async move {
            let worker = updater.clone();
            let result = tokio::task::spawn_blocking(move || {
                let replaced = steps::replace_binary(
                    &worker.env.binary_path,
                    &download.path,
                    &mut download.file,
                );
                match replaced {
                    Ok(()) => {
                        // The new binary takes over; there is no state to report.
                        worker
                            .env
                            .restarter
                            .restart(tools::valetudo_version(), &new_version);
                        Ok(())
                    }
                    Err(e) => Err((e.to_string(), download)),
                }
            })
            .await;
            let mut inner = updater.inner.lock().unwrap();
            match result {
                Ok(Ok(())) => {}
                Ok(Err((message, download))) => {
                    // Kept so that the next reconfiguration or timeout tidies it up.
                    inner.download = Some(download);
                    inner.state = UpdaterError::unclassified(message).into_state();
                }
                Err(e) => inner.state = UpdaterError::unclassified(e.to_string()).into_state(),
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::http::testing::FakeHttpClient;
    use super::provider::GithubValetudoUpdateProvider;
    use super::*;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;
    use serde_json::json;
    use valetudo_types::state::{StateAttribute, StatusFlag, StatusValue};

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const MIB: u64 = 1024 * 1024;

    #[derive(Default)]
    struct FakeRestarter {
        restarts: Mutex<Vec<(String, String)>>,
    }

    impl Restarter for FakeRestarter {
        fn restart(&self, previous_version: &str, new_version: &str) {
            self.restarts
                .lock()
                .unwrap()
                .push((previous_version.into(), new_version.into()));
        }
    }

    struct Fixture {
        updater: Arc<Updater>,
        config: Arc<Configuration>,
        robot: Arc<dyn ValetudoRobot>,
        http: Arc<FakeHttpClient>,
        restarter: Arc<FakeRestarter>,
        dir: PathBuf,
    }

    /// An updater whose whole world is a scratch directory: a stand-in
    /// "binary", a download directory, canned HTTP and a restart that only
    /// takes notes.
    fn fixture(name: &str, embedded: bool) -> Fixture {
        let dir =
            std::env::temp_dir().join(format!("valetudo-rs-updater-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tmp")).unwrap();
        std::fs::write(dir.join("valetudo"), "old binary").unwrap();
        let config = Arc::new(Configuration::load(dir.join("config.json")));
        config.set("embedded", json!(embedded));
        let robot = MockValetudoRobot::create(config.clone(), Arc::new(ValetudoEventStore::new()));
        let http = Arc::new(FakeHttpClient::default());
        let restarter = Arc::new(FakeRestarter::default());
        let env = UpdaterEnvironment {
            binary_path: dir.join("valetudo"),
            tmp_dir: dir.join("tmp"),
            shm_dir: dir.join("shm"),
            http: http.clone(),
            restarter: restarter.clone(),
            disk_space: Arc::new(|_| {
                Some(DiskSpaceInfo {
                    total: 500 * MIB,
                    free: 100 * MIB,
                })
            }),
            is_writable: Arc::new(|_| true),
            lowmem: false,
            arch: Some("armv7"),
        };
        let updater = Updater::new(config.clone(), robot.clone(), env);
        Fixture {
            updater,
            config,
            robot,
            http,
            restarter,
            dir,
        }
    }

    impl Fixture {
        fn dock(&self) {
            self.robot.core().upsert_attribute(StateAttribute::status(
                StatusValue::Docked,
                StatusFlag::None,
                None,
            ));
        }

        /// Publishes release `version` with an armv7 binary holding `content`.
        fn publish(&self, version: &str, content: &str, checksum: &str) {
            self.http.respond(
                GithubValetudoUpdateProvider::RELEASES_URL,
                json!([
                    {"tag_name": version, "published_at": "2026-12-01T10:00:00Z", "body": "news",
                     "prerelease": false, "draft": false, "url": "https://api.example/release"},
                    {"tag_name": tools::valetudo_version(), "published_at": "2026-10-01T10:00:00Z",
                     "body": "current", "prerelease": false, "draft": false, "url": "https://api.example/current"}
                ])
                .to_string(),
            );
            self.http.respond(
                "https://api.example/release",
                json!({"assets": [
                    {"name": "valetudo-armv7", "browser_download_url": "https://dl.example/armv7"},
                    {"name": provider::MANIFEST_NAME, "browser_download_url": "https://dl.example/manifest"}
                ]})
                .to_string(),
            );
            self.http.respond(
                "https://dl.example/manifest",
                json!({"version": version, "sha256sums": {"valetudo-armv7": checksum}}).to_string(),
            );
            self.http.respond("https://dl.example/armv7", content);
        }

        /// Waits for the running step to leave its state.
        async fn settled(&self) -> UpdaterState {
            for _ in 0..500 {
                let state = self.updater.state();
                if !state.common().busy {
                    return state;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("the step did not finish: {:?}", self.updater.state());
        }

        fn error(state: UpdaterState) -> (Option<UpdaterErrorType>, String) {
            match state {
                UpdaterState::Error { type_, message, .. } => (type_, message),
                other => panic!("expected an error state, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn configuration_decides_the_starting_state() {
        let f = fixture("config", true);
        assert_eq!(
            serde_json::to_value(f.updater.state()).unwrap()["currentVersion"],
            json!(tools::valetudo_version())
        );
        let mut updater = f.config.get("updater");
        updater["enabled"] = json!(false);
        f.config.set("updater", updater.clone());
        assert!(matches!(f.updater.state(), UpdaterState::Disabled { .. }));
        assert_eq!(
            f.updater.trigger_check(false),
            Err("Updates can only be started when the updaters state is idle or error".into())
        );
        updater["enabled"] = json!(true);
        updater["updateProvider"]["type"] = json!("github_nightly");
        f.config.set("updater", updater);
        assert_eq!(
            serde_json::to_value(f.updater.state()).unwrap()["currentVersion"],
            json!(tools::commit_id())
        );
    }

    #[tokio::test]
    async fn steps_are_refused_out_of_order() {
        let f = fixture("order", true);
        assert_eq!(
            f.updater.trigger_download(),
            Err("Downloads can only be started when there's pending approval".into())
        );
        assert_eq!(
            f.updater.trigger_apply(),
            Err("Can only apply if there's finalization pending".into())
        );
    }

    #[tokio::test]
    async fn checks_need_an_embedded_docked_robot() {
        let f = fixture("not-embedded", false);
        f.updater.trigger_check(false).unwrap();
        assert!(f.updater.state().common().busy);
        assert_eq!(
            Fixture::error(f.settled().await),
            (
                Some(UpdaterErrorType::NotEmbedded),
                "Updating is only possible in embedded mode".into()
            )
        );

        let f = fixture("not-docked", true);
        f.robot.core().upsert_attribute(StateAttribute::status(
            StatusValue::Cleaning,
            StatusFlag::None,
            None,
        ));
        f.updater.trigger_check(false).unwrap();
        assert_eq!(
            Fixture::error(f.settled().await),
            (
                Some(UpdaterErrorType::NotDocked),
                "Updating is only possible while the robot is docked".into()
            )
        );
        // An error state allows a new check.
        assert_eq!(f.updater.trigger_check(false), Ok(()));
        assert!(f.http.requested.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn check_failures_are_reported() {
        let f = fixture("check-fail", true);
        f.dock();
        f.updater.trigger_check(false).unwrap();
        assert_eq!(
            Fixture::error(f.settled().await),
            (
                Some(UpdaterErrorType::DownloadFailed),
                "Error while fetching releases".into()
            )
        );

        f.http
            .respond(GithubValetudoUpdateProvider::RELEASES_URL, "[]");
        f.updater.trigger_check(false).unwrap();
        assert_eq!(
            Fixture::error(f.settled().await),
            (Some(UpdaterErrorType::NoRelease), "No release found".into())
        );

        // The release has no binary for this host's architecture and memory.
        f.publish("2099.01.0", "abc", ABC_SHA256);
        f.http.respond(
            "https://api.example/release",
            json!({"assets": [
                {"name": "valetudo-aarch64", "browser_download_url": "https://dl.example/aarch64"},
                {"name": provider::MANIFEST_NAME, "browser_download_url": "https://dl.example/manifest"}
            ]})
            .to_string(),
        );
        f.updater.trigger_check(false).unwrap();
        assert_eq!(
            Fixture::error(f.settled().await),
            (
                Some(UpdaterErrorType::NoMatchingBinary),
                "Release 2099.01.0 doesn't feature a valetudo-armv7 binary.".into()
            )
        );
    }

    #[tokio::test]
    async fn the_newest_version_needs_no_update() {
        let f = fixture("up-to-date", true);
        f.dock();
        f.http.respond(
            GithubValetudoUpdateProvider::RELEASES_URL,
            json!([{"tag_name": tools::valetudo_version(), "published_at": "2026-10-01T10:00:00Z",
                "body": "current", "prerelease": false, "draft": false, "url": "https://api.example/current"}])
            .to_string(),
        );
        f.updater.trigger_check(false).unwrap();
        let state = serde_json::to_value(f.settled().await).unwrap();
        assert_eq!(
            state["__class"],
            json!("ValetudoUpdaterNoUpdateRequiredState")
        );
        assert_eq!(state["currentVersion"], json!(tools::valetudo_version()));
        assert_eq!(state["changelog"], json!("current"));
    }

    #[tokio::test]
    async fn a_full_update_replaces_the_binary_and_restarts() {
        let f = fixture("full", true);
        f.dock();
        f.publish("2099.01.0", "abc", ABC_SHA256);

        f.updater.trigger_check(false).unwrap();
        let UpdaterState::ApprovalPending {
            version,
            release_timestamp,
            changelog,
            download_url,
            expected_hash,
            download_path,
            ..
        } = f.settled().await
        else {
            panic!("expected an update: {:?}", f.updater.state());
        };
        assert_eq!(version, "2099.01.0");
        assert_eq!(
            release_timestamp.as_deref(),
            Some("2026-12-01T10:00:00.000Z")
        );
        assert_eq!(changelog.as_deref(), Some("news"));
        assert_eq!(download_url, "https://dl.example/armv7");
        assert_eq!(expected_hash, ABC_SHA256);
        assert!(Path::new(&download_path).starts_with(f.dir.join("tmp")));
        // A check is not possible while an update waits for approval.
        assert!(f.updater.trigger_check(false).is_err());

        f.updater.trigger_download().unwrap();
        assert!(matches!(
            f.updater.state(),
            UpdaterState::Downloading { .. }
        ));
        let state = f.settled().await;
        let UpdaterState::ApplyPending {
            download_path_fd, ..
        } = &state
        else {
            panic!("expected a finished download: {state:?}");
        };
        assert!(*download_path_fd > 2);
        assert_eq!(std::fs::read(&download_path).unwrap(), b"abc");
        assert_eq!(
            std::fs::read(f.dir.join("valetudo")).unwrap(),
            b"old binary"
        );

        f.updater.trigger_apply().unwrap();
        for _ in 0..500 {
            if !f.restarter.restarts.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(
            *f.restarter.restarts.lock().unwrap(),
            vec![(
                tools::valetudo_version().to_string(),
                "2099.01.0".to_string()
            )]
        );
        assert!(!Path::new(&download_path).exists());
        let binary = f.dir.join("valetudo");
        std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o644))
            .unwrap();
        assert_eq!(std::fs::read(&binary).unwrap(), b"abc");
    }

    #[tokio::test]
    async fn a_tampered_download_is_rejected() {
        let f = fixture("tampered", true);
        f.dock();
        f.publish("2099.01.0", "abd", ABC_SHA256);
        f.updater.trigger_check(false).unwrap();
        let UpdaterState::ApprovalPending { download_path, .. } = f.settled().await else {
            panic!("expected an update: {:?}", f.updater.state());
        };
        f.updater.trigger_download().unwrap();
        let (type_, message) = Fixture::error(f.settled().await);
        assert_eq!(type_, Some(UpdaterErrorType::InvalidChecksum));
        assert!(message.starts_with(&format!("Expected Checksum: {ABC_SHA256}. Actual: ")));
        assert!(!Path::new(&download_path).exists());
        assert!(f.updater.trigger_apply().is_err());
        assert_eq!(
            std::fs::read(f.dir.join("valetudo")).unwrap(),
            b"old binary"
        );
    }

    #[tokio::test]
    async fn reconfiguring_discards_a_pending_download() {
        let f = fixture("discard", true);
        f.dock();
        f.publish("2099.01.0", "abc", ABC_SHA256);
        f.updater.trigger_check(true).unwrap();
        let UpdaterState::ApprovalPending { download_path, .. } = f.settled().await else {
            panic!("expected an update: {:?}", f.updater.state());
        };
        f.updater.trigger_download().unwrap();
        assert!(matches!(
            f.settled().await,
            UpdaterState::ApplyPending { .. }
        ));
        assert!(Path::new(&download_path).exists());

        f.config.set("updater", f.config.get("updater"));
        assert!(matches!(f.updater.state(), UpdaterState::Idle { .. }));
        assert!(!Path::new(&download_path).exists());
        assert!(f.restarter.restarts.lock().unwrap().is_empty());
    }
}
