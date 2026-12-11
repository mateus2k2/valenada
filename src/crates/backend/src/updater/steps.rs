//! The three steps of an update: check for one, download it, apply it.

use super::http::HttpClient;
use super::provider::UpdateProvider;
use super::utils::{self, StorageFacts};
use super::{UpdaterEnvironment, UpdaterError};
use crate::core::ValetudoRobot;
use crate::{log_error, log_warn, logger};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use valetudo_types::services::{UpdaterErrorType, UpdaterState, UpdaterStateCommon};
use valetudo_types::state::{AttributeClass, AttributeMatcher, StateAttribute, StatusValue};

pub(super) fn common() -> UpdaterStateCommon {
    UpdaterStateCommon {
        meta_data: Default::default(),
        timestamp: logger::iso_now(),
        busy: false,
    }
}

/// The name of the release binary this host needs.
pub fn required_binary_name(arch: Option<&str>, lowmem: bool, upx: bool) -> String {
    format!(
        "valetudo-{}{}{}",
        arch.unwrap_or("undefined"),
        if lowmem { "-lowmem" } else { "" },
        if upx { ".upx" } else { "" }
    )
}

/// Looks for an update. The result is the state to show: an update waiting
/// for approval, or the news that none is needed.
pub async fn check(
    embedded: bool,
    force: bool,
    robot: &Arc<dyn ValetudoRobot>,
    provider: &Arc<dyn UpdateProvider>,
    env: &UpdaterEnvironment,
) -> Result<UpdaterState, UpdaterError> {
    let current_version = provider.current_version();
    if !embedded {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotEmbedded,
            "Updating is only possible in embedded mode",
        ));
    }
    if robot.poll_state().await.is_err() {
        return Err(UpdaterError::new(
            UpdaterErrorType::Unknown,
            "Error while polling the robots state",
        ));
    }
    let docked = matches!(
        robot
            .core()
            .first_matching_attribute(&AttributeMatcher::class(AttributeClass::Status)),
        Some(StateAttribute::Status {
            value: StatusValue::Docked,
            ..
        })
    );
    if !docked {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotDocked,
            "Updating is only possible while the robot is docked",
        ));
    }

    let survey = utils::storage_survey(&StorageFacts {
        binary_path: &env.binary_path,
        binary_writable: (env.is_writable)(&env.binary_path),
        binary_space: (env.disk_space)(&env.binary_path),
        tmp_path: &env.tmp_dir,
        tmp_space: (env.disk_space)(&env.tmp_dir),
        shm_path: &env.shm_dir,
        shm_space: (env.disk_space)(&env.shm_dir),
        is_writable: &*env.is_writable,
    })?;
    let required_binary = required_binary_name(env.arch, env.lowmem, survey.requires_upx);

    let releases = provider.fetch_releases().await.map_err(|e| {
        log_error!("Error while fetching releases {e}");
        UpdaterError::new(
            UpdaterErrorType::DownloadFailed,
            "Error while fetching releases",
        )
    })?;
    let (release, update_required) =
        utils::determine_release_to_download(&releases, &current_version, force)?;
    if !update_required {
        let changelog = release
            .changelog
            .clone()
            .filter(|c| release.version == current_version && !c.is_empty());
        return Ok(UpdaterState::NoUpdateRequired {
            common: common(),
            current_version,
            changelog,
        });
    }

    let binaries = provider
        .fetch_binaries_for_release(release)
        .await
        .map_err(|e| {
            let message = format!(
                "Error while fetching release binaries for {}",
                release.version
            );
            log_error!("{message} {e}");
            UpdaterError::new(UpdaterErrorType::DownloadFailed, message)
        })?;
    let Some(binary) = binaries.iter().find(|b| b.name == required_binary) else {
        return Err(UpdaterError::new(
            UpdaterErrorType::NoMatchingBinary,
            format!(
                "Release {} doesn't feature a {required_binary} binary.",
                release.version
            ),
        ));
    };
    Ok(UpdaterState::ApprovalPending {
        common: common(),
        version: release.version.clone(),
        release_timestamp: release.release_timestamp_iso(),
        changelog: release.changelog.clone(),
        download_url: binary.download_url.clone(),
        expected_hash: binary.sha256sum.clone(),
        download_path: survey
            .download_path
            .join(uuid::Uuid::new_v4().to_string())
            .display()
            .to_string(),
    })
}

/// How far a download is, in whole percent.
pub fn download_percentage(total_bytes: u64, expected_bytes: u64) -> u8 {
    let percent = (total_bytes as f64 / expected_bytes as f64 * 100.0).round();
    percent.clamp(0.0, 100.0) as u8
}

fn discard(file: Option<File>, path: &Path) {
    if let Some(file) = file {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
}

/// Downloads `url` to `path` and verifies its SHA-256. Returns the open file
/// of the verified download. A failed or mismatching download is removed.
/// Blocks; meant for a blocking thread.
pub fn download(
    http: &dyn HttpClient,
    url: &str,
    path: &Path,
    expected_hash: &str,
    on_progress: &dyn Fn(u8),
) -> Result<File, UpdaterError> {
    let mut file: Option<File> = None;
    let fetched = (|| -> Result<(), String> {
        let mut response = http.get(url)?;
        let expected_size = response.content_length.filter(|l| *l > 0);
        let target = file.insert(
            File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(path)
                .map_err(|e| e.to_string())?,
        );
        let report = |total: u64| {
            if let Some(expected) = expected_size {
                on_progress(download_percentage(total, expected));
            }
        };
        let mut total = 0u64;
        let mut buffer = [0u8; 16 * 1024];
        loop {
            let read = response.body.read(&mut buffer).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            target
                .write_all(&buffer[..read])
                .map_err(|e| e.to_string())?;
            total += read as u64;
            report(total);
        }
        report(total);
        target.sync_all().map_err(|e| e.to_string())
    })();
    if let Err(e) = fetched {
        log_error!("Error while downloading release binary {e}");
        discard(file, path);
        return Err(UpdaterError::new(
            UpdaterErrorType::DownloadFailed,
            "Error while downloading release binary",
        ));
    }
    // INFALLIBLE: a successful fetch has opened the file.
    let Some(mut file) = file else {
        return Err(UpdaterError::new(
            UpdaterErrorType::DownloadFailed,
            "Error while downloading release binary",
        ));
    };

    let checksum = file
        .seek(SeekFrom::Start(0))
        .and_then(|_| utils::sha256_hex(&mut file));
    let checksum = match checksum {
        Ok(checksum) => checksum,
        Err(e) => {
            log_error!("Error while calculating downloaded binary checksum {e}");
            discard(Some(file), path);
            return Err(UpdaterError::new(
                UpdaterErrorType::Unknown,
                "Error while calculating downloaded binary checksum",
            ));
        }
    };
    if checksum != expected_hash {
        discard(Some(file), path);
        return Err(UpdaterError::new(
            UpdaterErrorType::InvalidChecksum,
            format!("Expected Checksum: {expected_hash}. Actual: {checksum}"),
        ));
    }
    Ok(file)
}

/// Where the new binary is assembled before it takes the old one's place.
pub fn staging_path(binary_path: &Path) -> PathBuf {
    let mut name = binary_path.file_name().unwrap_or_default().to_os_string();
    name.push(".upd");
    binary_path.with_file_name(name)
}

/// Puts the downloaded file in the place of the binary at `binary_path`: it
/// is copied next to it first and then renamed over it, so the binary is
/// never half-written. The download is removed. On failure the copy is
/// removed and the binary is left as it was. Blocks.
pub fn replace_binary(
    binary_path: &Path,
    download_path: &Path,
    download: &mut File,
) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let staging = staging_path(binary_path);
    let result = (|| {
        download.seek(SeekFrom::Start(0))?;
        // Executable by all and nothing else, like the original's file mode.
        let mut staged = File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o111)
            .open(&staging)?;
        std::io::copy(download, &mut staged)?;
        staged.sync_all()?;
        drop(staged);
        // The download usually sits on a RAM disk; it may already be gone.
        let _ = std::fs::remove_file(download_path);
        std::fs::rename(&staging, binary_path)
    })();
    if result.is_err() {
        if let Err(e) = std::fs::remove_file(&staging) {
            log_warn!("Error while deleting tmp file {} {e}", staging.display());
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::super::http::testing::FakeHttpClient;
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valetudo-rs-updater-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn binary_names_follow_the_host() {
        assert_eq!(
            required_binary_name(Some("armv7"), false, false),
            "valetudo-armv7"
        );
        assert_eq!(
            required_binary_name(Some("armv7"), true, true),
            "valetudo-armv7-lowmem.upx"
        );
        assert_eq!(
            required_binary_name(Some("aarch64"), false, true),
            "valetudo-aarch64.upx"
        );
        assert_eq!(
            required_binary_name(None, false, false),
            "valetudo-undefined"
        );
    }

    #[test]
    fn progress_is_whole_percent_within_bounds() {
        assert_eq!(download_percentage(0, 200), 0);
        assert_eq!(download_percentage(1, 200), 1);
        assert_eq!(download_percentage(99, 200), 50);
        assert_eq!(download_percentage(200, 200), 100);
        assert_eq!(download_percentage(300, 200), 100);
    }

    #[test]
    fn a_verified_download_is_kept_open() {
        let dir = temp_dir("download-ok");
        let path = dir.join("update");
        let http = FakeHttpClient::default();
        http.respond("https://dl.example/bin", "abc");
        let progress = Mutex::new(Vec::new());
        let mut file = download(&http, "https://dl.example/bin", &path, ABC_SHA256, &|p| {
            progress.lock().unwrap().push(p)
        })
        .unwrap();
        assert_eq!(*progress.lock().unwrap(), vec![100, 100]);
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        // The handle is at the end after hashing; the file is intact.
        let mut rest = Vec::new();
        file.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    }

    #[test]
    fn a_wrong_checksum_removes_the_download() {
        let dir = temp_dir("download-bad");
        let path = dir.join("update");
        let http = FakeHttpClient::default();
        http.respond("https://dl.example/bin", "abd");
        let error =
            download(&http, "https://dl.example/bin", &path, ABC_SHA256, &|_| {}).unwrap_err();
        assert_eq!(error.type_, Some(UpdaterErrorType::InvalidChecksum));
        assert_eq!(
            error.message,
            format!(
                "Expected Checksum: {ABC_SHA256}. Actual: a52d159f262b2c6ddb724a61840befc36eb30c88877a4030b65cbe86298449c9"
            )
        );
        assert!(!path.exists());
    }

    #[test]
    fn a_failed_request_leaves_nothing_behind() {
        let dir = temp_dir("download-fail");
        let path = dir.join("update");
        let http = FakeHttpClient::default();
        http.fail("https://dl.example/bin", "503 - Service Unavailable");
        let error =
            download(&http, "https://dl.example/bin", &path, ABC_SHA256, &|_| {}).unwrap_err();
        assert_eq!(error.type_, Some(UpdaterErrorType::DownloadFailed));
        assert_eq!(error.message, "Error while downloading release binary");
        assert!(!path.exists());
        // An unwritable target fails the same way.
        http.respond("https://dl.example/bin", "abc");
        let missing = dir.join("no-such-dir").join("update");
        let error = download(
            &http,
            "https://dl.example/bin",
            &missing,
            ABC_SHA256,
            &|_| {},
        )
        .unwrap_err();
        assert_eq!(error.type_, Some(UpdaterErrorType::DownloadFailed));
    }

    #[test]
    fn the_binary_is_replaced_in_one_step() {
        let dir = temp_dir("apply-ok");
        let binary = dir.join("valetudo");
        let download_path = dir.join("download");
        std::fs::write(&binary, "old").unwrap();
        std::fs::write(&download_path, "new binary").unwrap();
        let mut download = File::open(&download_path).unwrap();
        // Reading ahead must not matter: the copy starts at the beginning.
        download.seek(SeekFrom::End(0)).unwrap();

        replace_binary(&binary, &download_path, &mut download).unwrap();
        assert_eq!(
            std::fs::metadata(&binary).unwrap().permissions().mode() & 0o777,
            0o111
        );
        // Execute-only: make it readable to look inside.
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(std::fs::read_to_string(&binary).unwrap(), "new binary");
        assert!(!download_path.exists());
        assert!(!staging_path(&binary).exists());
        assert_eq!(staging_path(&binary), dir.join("valetudo.upd"));
    }

    #[test]
    fn a_failed_replacement_keeps_the_old_binary() {
        let dir = temp_dir("apply-fail");
        // The "binary" is a non-empty directory, which a file cannot be renamed over.
        let binary = dir.join("valetudo");
        std::fs::create_dir_all(binary.join("inside")).unwrap();
        let download_path = dir.join("download");
        std::fs::write(&download_path, "new binary").unwrap();
        let mut download = File::open(&download_path).unwrap();

        assert!(replace_binary(&binary, &download_path, &mut download).is_err());
        assert!(binary.join("inside").is_dir());
        assert!(!staging_path(&binary).exists());
    }
}
