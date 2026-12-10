//! Decisions the update check makes: where to download to, which release to
//! take, and the checksum that guards the download.

use super::provider::ValetudoRelease;
use super::UpdaterError;
use crate::linux_tools::DiskSpaceInfo;
use std::io::Read;
use std::path::{Path, PathBuf};
use valetudo_types::services::UpdaterErrorType;

pub const SPACE_REQUIRED_REGULAR: u64 = 40 * 1024 * 1024;
pub const SPACE_REQUIRED_UPX: u64 = 20 * 1024 * 1024;

/// What the storage survey looks at.
pub struct StorageFacts<'a> {
    pub binary_path: &'a Path,
    pub binary_writable: bool,
    pub binary_space: Option<DiskSpaceInfo>,
    pub tmp_path: &'a Path,
    pub tmp_space: Option<DiskSpaceInfo>,
    pub shm_path: &'a Path,
    pub shm_space: Option<DiskSpaceInfo>,
    /// Whether the given download directory can be written to.
    pub is_writable: &'a dyn Fn(&Path) -> bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageSurvey {
    /// Whether only the compressed binary fits.
    pub requires_upx: bool,
    /// The directory to download into.
    pub download_path: PathBuf,
}

/// Decides whether there is room for an update and where to download it.
/// The compressed (UPX) binary is chosen when space is tight, and always on
/// small storage.
pub fn storage_survey(facts: &StorageFacts) -> Result<StorageSurvey, UpdaterError> {
    let binary = facts.binary_path.display();
    let (tmp, shm) = (facts.tmp_path.display(), facts.shm_path.display());
    if !facts.binary_writable {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotWritable,
            format!("Updating is impossible because binary location \"{binary}\" is not writable."),
        ));
    }
    let Some(binary_space) = facts.binary_space else {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotEnoughSpace,
            format!("Unable to determine the free space of {binary}."),
        ));
    };
    if facts.tmp_space.is_none() && facts.shm_space.is_none() {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotEnoughSpace,
            format!("Unable to determine the free space of both {tmp} and {shm}."),
        ));
    }

    let (mut requires_upx, mut space_required) = if binary_space.free > SPACE_REQUIRED_REGULAR {
        (false, SPACE_REQUIRED_REGULAR)
    } else if binary_space.free > SPACE_REQUIRED_UPX {
        (true, SPACE_REQUIRED_UPX)
    } else {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotEnoughSpace,
            format!(
                "Updating is impossible because there's not enough space to store the new binary at {binary}.\nRequired: at least {SPACE_REQUIRED_UPX} bytes. Available: {} bytes.",
                binary_space.free
            ),
        ));
    };
    if binary_space.total < SPACE_REQUIRED_REGULAR * 3 {
        requires_upx = true;
        space_required = SPACE_REQUIRED_UPX;
    }

    let fits =
        |space: Option<DiskSpaceInfo>, required: u64| space.is_some_and(|s| s.free > required);
    let pick = |required: u64| {
        if fits(facts.tmp_space, required) {
            Some(facts.tmp_path)
        } else if fits(facts.shm_space, required) {
            Some(facts.shm_path)
        } else {
            None
        }
    };
    let mut download_path = pick(space_required);
    if download_path.is_none() && !requires_upx {
        // The compressed binary may fit where the regular one does not.
        requires_upx = true;
        space_required = SPACE_REQUIRED_UPX;
        download_path = pick(space_required);
    }
    let Some(download_path) = download_path else {
        return Err(match (facts.tmp_space, facts.shm_space) {
            (Some(tmp_space), Some(shm_space)) => UpdaterError::new(
                UpdaterErrorType::NotEnoughSpace,
                format!(
                    "\n                Updating is impossible because there's no download location with enough free space available.\n                Required: {space_required} bytes. \n                \n                {tmp} only has {} bytes of free space. \n                {shm} only has {} bytes of free space.\n                ",
                    tmp_space.free, shm_space.free
                ),
            ),
            // The original trips over the missing figure while writing its message.
            _ => UpdaterError::unclassified("Cannot read properties of null (reading 'free')"),
        });
    };
    if !(facts.is_writable)(download_path) {
        return Err(UpdaterError::new(
            UpdaterErrorType::NotWritable,
            format!(
                "Updating is impossible because download location \"{}\" is not writable.",
                download_path.display()
            ),
        ));
    }
    Ok(StorageSurvey {
        requires_upx,
        download_path: download_path.to_path_buf(),
    })
}

/// Whether the mode bits of a file let the given user write to it.
pub fn mode_allows_write(
    mode: u32,
    owner: u32,
    group: u32,
    euid: u32,
    egid: u32,
    groups: &[u32],
) -> bool {
    if euid == 0 {
        return true;
    }
    if euid == owner {
        mode & 0o200 != 0
    } else if egid == group || groups.contains(&group) {
        mode & 0o020 != 0
    } else {
        mode & 0o002 != 0
    }
}

/// The ids on a line of `/proc/self/status`, e.g. `Uid:` or `Groups:`.
fn status_ids(status: &str, key: &str) -> Vec<u32> {
    status
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .map(|rest| {
            rest.split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The effective user and group ids of this process, and its other groups.
pub fn process_ids() -> (u32, u32, Vec<u32>) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    // Each line lists the real, effective, saved and file system id.
    let effective = |key: &str| status_ids(&status, key).get(1).copied().unwrap_or(u32::MAX);
    (
        effective("Uid:"),
        effective("Gid:"),
        status_ids(&status, "Groups:"),
    )
}

/// Whether this process may write to `path`, judged by ownership and mode
/// bits. (The original asks the kernel with `access(2)`, which also knows
/// about read-only file systems; those show up when the update is applied.)
pub fn is_writable(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let (euid, egid, groups) = process_ids();
    mode_allows_write(meta.mode(), meta.uid(), meta.gid(), euid, egid, &groups)
}

/// Picks the release to update to. That is the newest one, unless the
/// current version is in the list: then it is the one right after it, so
/// that no release is skipped. `update_required` is false when the current
/// version is already the newest.
pub fn determine_release_to_download<'a>(
    releases: &'a [ValetudoRelease],
    current_version: &str,
    force: bool,
) -> Result<(&'a ValetudoRelease, bool), UpdaterError> {
    let Some(latest) = releases.first() else {
        return Err(UpdaterError::new(
            UpdaterErrorType::NoRelease,
            "No release found",
        ));
    };
    if force {
        return Ok((latest, true));
    }
    Ok(
        match releases.iter().position(|r| r.version == current_version) {
            None => (latest, true),
            Some(0) => (latest, false),
            Some(index) => (&releases[index - 1], true),
        },
    )
}

const SHA256_ROUND_CONSTANTS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 (FIPS 180-4), fed in pieces.
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            filled: 0,
            length: 0,
        }
    }
}

impl Sha256 {
    fn compress(&mut self) {
        let mut w = [0u32; 64];
        for (i, word) in self.block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(SHA256_ROUND_CONSTANTS[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.length += data.len() as u64;
        while !data.is_empty() {
            let take = (64 - self.filled).min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled == 64 {
                self.compress();
                self.filled = 0;
            }
        }
    }

    /// The digest as lower-case hex.
    pub fn finish_hex(mut self) -> String {
        let bits = self.length.wrapping_mul(8);
        self.update(&[0x80]);
        while self.filled != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state.iter().map(|w| format!("{w:08x}")).collect()
    }
}

/// The SHA-256 of everything `reader` yields, as lower-case hex.
pub fn sha256_hex(reader: &mut dyn Read) -> std::io::Result<String> {
    let mut hash = Sha256::default();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut buffer)? {
            0 => return Ok(hash.finish_hex()),
            n => hash.update(&buffer[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn space(total: u64, free: u64) -> Option<DiskSpaceInfo> {
        Some(DiskSpaceInfo {
            total: total * MIB,
            free: free * MIB,
        })
    }

    fn survey(
        binary: Option<DiskSpaceInfo>,
        tmp: Option<DiskSpaceInfo>,
        shm: Option<DiskSpaceInfo>,
    ) -> Result<StorageSurvey, UpdaterError> {
        storage_survey(&StorageFacts {
            binary_path: Path::new("/data/valetudo"),
            binary_writable: true,
            binary_space: binary,
            tmp_path: Path::new("/tmp"),
            tmp_space: tmp,
            shm_path: Path::new("/dev/shm"),
            shm_space: shm,
            is_writable: &|_| true,
        })
    }

    fn ok(requires_upx: bool, path: &str) -> Result<StorageSurvey, UpdaterError> {
        Ok(StorageSurvey {
            requires_upx,
            download_path: PathBuf::from(path),
        })
    }

    #[test]
    fn roomy_storage_takes_the_regular_binary() {
        assert_eq!(
            survey(space(500, 100), space(100, 50), space(100, 50)),
            ok(false, "/tmp")
        );
        // /tmp too full: /dev/shm is next.
        assert_eq!(
            survey(space(500, 100), space(100, 30), space(100, 50)),
            ok(false, "/dev/shm")
        );
    }

    #[test]
    fn tight_storage_takes_the_compressed_binary() {
        // Little free space next to the binary.
        assert_eq!(
            survey(space(500, 30), space(100, 50), None),
            ok(true, "/tmp")
        );
        // A small disk, however empty.
        assert_eq!(
            survey(space(100, 90), space(100, 50), None),
            ok(true, "/tmp")
        );
        // No download location fits the regular binary, one fits the compressed.
        assert_eq!(
            survey(space(500, 100), space(100, 10), space(100, 25)),
            ok(true, "/dev/shm")
        );
    }

    #[test]
    fn impossible_updates_say_why() {
        let error = |r: Result<StorageSurvey, UpdaterError>| r.unwrap_err();
        let no_space = error(survey(space(500, 10), space(100, 50), None));
        assert_eq!(no_space.type_, Some(UpdaterErrorType::NotEnoughSpace));
        assert_eq!(
            no_space.message,
            "Updating is impossible because there's not enough space to store the new binary at /data/valetudo.\nRequired: at least 20971520 bytes. Available: 10485760 bytes."
        );
        assert_eq!(
            error(survey(None, space(100, 50), None)).message,
            "Unable to determine the free space of /data/valetudo."
        );
        assert_eq!(
            error(survey(space(500, 100), None, None)).message,
            "Unable to determine the free space of both /tmp and /dev/shm."
        );
        let nowhere = error(survey(space(500, 100), space(100, 1), space(100, 2)));
        assert_eq!(nowhere.type_, Some(UpdaterErrorType::NotEnoughSpace));
        assert!(nowhere.message.contains("Required: 20971520 bytes. \n"));
        assert!(nowhere
            .message
            .contains("/dev/shm only has 2097152 bytes of free space.\n"));
        assert_eq!(
            error(survey(space(500, 100), space(100, 1), None)),
            UpdaterError::unclassified("Cannot read properties of null (reading 'free')")
        );

        let facts = |binary_writable, is_writable: &'static dyn Fn(&Path) -> bool| StorageFacts {
            binary_path: Path::new("/data/valetudo"),
            binary_writable,
            binary_space: space(500, 100),
            tmp_path: Path::new("/tmp"),
            tmp_space: space(100, 50),
            shm_path: Path::new("/dev/shm"),
            shm_space: None,
            is_writable,
        };
        let read_only_binary = storage_survey(&facts(false, &|_| true)).unwrap_err();
        assert_eq!(read_only_binary.type_, Some(UpdaterErrorType::NotWritable));
        assert_eq!(
            read_only_binary.message,
            "Updating is impossible because binary location \"/data/valetudo\" is not writable."
        );
        assert_eq!(
            storage_survey(&facts(true, &|_| false))
                .unwrap_err()
                .message,
            "Updating is impossible because download location \"/tmp\" is not writable."
        );
    }

    #[test]
    fn write_permission_follows_owner_group_other() {
        // Root may always write.
        assert!(mode_allows_write(0o444, 1000, 1000, 0, 0, &[]));
        assert!(mode_allows_write(0o644, 1000, 1000, 1000, 1000, &[]));
        assert!(!mode_allows_write(0o444, 1000, 1000, 1000, 1000, &[]));
        // The owner's bits count for the owner, even when others may write.
        assert!(!mode_allows_write(0o466, 1000, 1000, 1000, 1000, &[]));
        assert!(mode_allows_write(0o664, 1000, 50, 2000, 50, &[]));
        assert!(mode_allows_write(0o664, 1000, 50, 2000, 60, &[50]));
        assert!(!mode_allows_write(0o664, 1000, 50, 2000, 60, &[70]));
        assert!(mode_allows_write(0o666, 1000, 50, 2000, 60, &[]));
        assert_eq!(
            status_ids("Name:\tx\nUid:\t1\t2\t3\t4\n", "Uid:"),
            [1, 2, 3, 4]
        );
    }

    fn release(version: &str) -> ValetudoRelease {
        ValetudoRelease {
            version: version.into(),
            release_timestamp: None,
            changelog: None,
            github_release_url: None,
        }
    }

    #[test]
    fn the_next_release_is_chosen() {
        let releases = [release("3"), release("2"), release("1")];
        let pick = |current: &str, force| {
            determine_release_to_download(&releases, current, force)
                .map(|(r, required)| (r.version.as_str(), required))
        };
        // Already on the newest.
        assert_eq!(pick("3", false), Ok(("3", false)));
        // One step at a time.
        assert_eq!(pick("1", false), Ok(("2", true)));
        assert_eq!(pick("2", false), Ok(("3", true)));
        // An unknown version (a nightly, say) goes to the newest.
        assert_eq!(pick("0.9", false), Ok(("3", true)));
        // Forced: the newest, even when already on it.
        assert_eq!(pick("3", true), Ok(("3", true)));
        assert_eq!(pick("1", true), Ok(("3", true)));
        let none = determine_release_to_download(&[], "1", false).unwrap_err();
        assert_eq!(none.type_, Some(UpdaterErrorType::NoRelease));
        assert_eq!(none.message, "No release found");
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        let hex = |data: &[u8]| sha256_hex(&mut std::io::Cursor::new(data)).unwrap();
        assert_eq!(
            hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // One million times "a", fed in uneven pieces.
        let mut hash = Sha256::default();
        let chunk = [b'a'; 1000];
        for i in 0..1000 {
            let split = i % 1000;
            hash.update(&chunk[..split]);
            hash.update(&chunk[split..]);
        }
        assert_eq!(
            hash.finish_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }
}
