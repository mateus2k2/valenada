//! Where updates come from: GitHub releases, GitHub nightly builds, or nowhere.

use super::http::HttpClient;
use crate::{logger, tools};
use serde_json::Value as Json;
use std::sync::Arc;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// A release an update provider knows about.
#[derive(Clone, Debug, PartialEq)]
pub struct ValetudoRelease {
    pub version: String,
    /// `None` when the provider gave no readable date.
    pub release_timestamp: Option<OffsetDateTime>,
    pub changelog: Option<String>,
    /// Where to ask GitHub for the release's assets.
    pub github_release_url: Option<String>,
}

impl ValetudoRelease {
    /// The release date the way JSON carries it.
    pub fn release_timestamp_iso(&self) -> Option<String> {
        self.release_timestamp.map(logger::iso)
    }
}

/// One downloadable binary of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValetudoReleaseBinary {
    pub name: String,
    pub sha256sum: String,
    pub download_url: String,
}

#[async_trait::async_trait]
pub trait UpdateProvider: Send + Sync {
    /// The version to compare releases against.
    fn current_version(&self) -> String {
        tools::valetudo_version().to_string()
    }

    /// The known releases, newest first.
    async fn fetch_releases(&self) -> Result<Vec<ValetudoRelease>, String>;

    async fn fetch_binaries_for_release(
        &self,
        release: &ValetudoRelease,
    ) -> Result<Vec<ValetudoReleaseBinary>, String>;
}

pub const MANIFEST_NAME: &str = "valetudo_release_manifest.json";

async fn get_json(http: &Arc<dyn HttpClient>, url: String) -> Result<Json, String> {
    let http = http.clone();
    tokio::task::spawn_blocking(move || http.get_json(&url))
        .await
        .map_err(|e| e.to_string())?
}

fn text(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::to_string)
}

fn parse_date(value: Option<&Json>) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value?.as_str()?, &Rfc3339).ok()
}

/// The checksum the manifest lists for `name`, or an empty one, which no
/// download can match.
fn checksum_for(manifest: &Json, name: &str) -> Result<String, String> {
    let sums = manifest
        .get("sha256sums")
        .filter(|s| !s.is_null())
        .ok_or("Cannot read properties of undefined (reading 'sha256sums')")?;
    Ok(text(sums.get(name)).unwrap_or_default())
}

/// Releases of the Valetudo repository on GitHub.
pub struct GithubValetudoUpdateProvider {
    http: Arc<dyn HttpClient>,
}

impl GithubValetudoUpdateProvider {
    pub const TYPE: &'static str = "github";
    pub const RELEASES_URL: &'static str = "https://api.github.com/repos/Hypfer/Valetudo/releases";

    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Self { http }
    }

    /// Final releases (no drafts or pre-releases) out of GitHub's release
    /// list, newest first.
    pub fn parse_release_overview(data: &[Json]) -> Vec<ValetudoRelease> {
        let mut releases: Vec<ValetudoRelease> = data
            .iter()
            .filter(|r| {
                r.get("prerelease") == Some(&Json::Bool(false))
                    && r.get("draft") == Some(&Json::Bool(false))
            })
            .map(|r| ValetudoRelease {
                version: text(r.get("tag_name")).unwrap_or_default(),
                release_timestamp: parse_date(r.get("published_at")),
                changelog: text(r.get("body")),
                github_release_url: text(r.get("url")),
            })
            .collect();
        releases.sort_by_key(|release| std::cmp::Reverse(release.release_timestamp));
        releases
    }
}

#[async_trait::async_trait]
impl UpdateProvider for GithubValetudoUpdateProvider {
    async fn fetch_releases(&self) -> Result<Vec<ValetudoRelease>, String> {
        match get_json(&self.http, Self::RELEASES_URL.to_string()).await? {
            Json::Array(data) => Ok(Self::parse_release_overview(&data)),
            _ => Err("GithubValetudoUpdateProvider: Received invalid releases response".into()),
        }
    }

    async fn fetch_binaries_for_release(
        &self,
        release: &ValetudoRelease,
    ) -> Result<Vec<ValetudoReleaseBinary>, String> {
        let url = release
            .github_release_url
            .clone()
            .filter(|u| !u.is_empty())
            .ok_or("Missing Github Release URL in Release Metadata")?;
        let response = get_json(&self.http, url).await?;
        let assets = response
            .get("assets")
            .and_then(Json::as_array)
            .ok_or("GithubValetudoUpdateProvider: Received invalid release response")?;
        let name = |asset: &Json| text(asset.get("name")).unwrap_or_default();
        let url = |asset: &Json| text(asset.get("browser_download_url")).unwrap_or_default();

        let manifest_asset = assets
            .iter()
            .find(|a| name(a) == MANIFEST_NAME)
            .ok_or_else(|| format!("GithubValetudoUpdateProvider: Missing {MANIFEST_NAME}"))?;
        let manifest = get_json(&self.http, url(manifest_asset)).await?;
        if manifest.get("version").and_then(Json::as_str) != Some(release.version.as_str()) {
            return Err(format!(
                "GithubValetudoUpdateProvider: Invalid {MANIFEST_NAME}"
            ));
        }
        assets
            .iter()
            .filter(|a| name(a) != MANIFEST_NAME)
            .map(|a| {
                Ok(ValetudoReleaseBinary {
                    sha256sum: checksum_for(&manifest, &name(a))?,
                    name: name(a),
                    download_url: url(a),
                })
            })
            .collect()
    }
}

/// The latest nightly build. Its version is a commit id.
pub struct GithubValetudoNightlyUpdateProvider {
    http: Arc<dyn HttpClient>,
}

impl GithubValetudoNightlyUpdateProvider {
    pub const TYPE: &'static str = "github_nightly";
    pub const REPO_URL: &'static str =
        "https://api.github.com/repos/Hypfer/valetudo-nightly-builds/branches/master";
    pub const ASSET_BASE_URL: &'static str =
        "https://raw.githubusercontent.com/Hypfer/valetudo-nightly-builds/master/";

    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Self { http }
    }

    /// Where in the nightly repository a binary of the given name lives.
    fn binary_path(name: &str) -> &'static str {
        match name {
            "valetudo-armv7" => "armv7/valetudo",
            "valetudo-armv7-lowmem" => "armv7/valetudo-lowmem",
            "valetudo-aarch64" => "aarch64/valetudo",
            "valetudo-armv7.upx" => "armv7/valetudo.upx",
            "valetudo-armv7-lowmem.upx" => "armv7/valetudo-lowmem.upx",
            "valetudo-aarch64.upx" => "aarch64/valetudo.upx",
            // What the original's lookup table yields for a name it lacks.
            _ => "undefined",
        }
    }

    async fn fetch_manifest(&self) -> Result<Json, String> {
        let manifest = get_json(
            &self.http,
            format!("{}{MANIFEST_NAME}", Self::ASSET_BASE_URL),
        )
        .await?;
        match &manifest {
            Json::Null | Json::Bool(false) => Err(format!(
                "GithubValetudoNightlyUpdateProvider: Invalid {MANIFEST_NAME}"
            )),
            Json::String(s) if s.is_empty() => Err(format!(
                "GithubValetudoNightlyUpdateProvider: Invalid {MANIFEST_NAME}"
            )),
            _ => Ok(manifest),
        }
    }
}

#[async_trait::async_trait]
impl UpdateProvider for GithubValetudoNightlyUpdateProvider {
    fn current_version(&self) -> String {
        tools::commit_id().to_string()
    }

    async fn fetch_releases(&self) -> Result<Vec<ValetudoRelease>, String> {
        let branch = get_json(&self.http, Self::REPO_URL.to_string()).await?;
        let commit = branch.get("commit");
        let inner = commit.and_then(|c| c.get("commit"));
        let filled = |v: Option<&Json>| text(v).filter(|s| !s.is_empty());
        let (Some(sha), Some(date), Some(message)) = (
            filled(commit.and_then(|c| c.get("sha"))),
            filled(
                inner
                    .and_then(|c| c.get("committer"))
                    .and_then(|c| c.get("date")),
            ),
            filled(inner.and_then(|c| c.get("message"))),
        ) else {
            return Err(
                "GithubValetudoNightlyUpdateProvider: Received invalid branch response".into(),
            );
        };
        // The manifest is the better source, but the branch alone will do.
        let manifest = self.fetch_manifest().await.ok();
        let from_manifest = |key: &str| text(manifest.as_ref().and_then(|m| m.get(key)));
        Ok(vec![ValetudoRelease {
            version: from_manifest("version").unwrap_or(sha),
            release_timestamp: parse_date(Some(&Json::String(date))),
            changelog: Some(from_manifest("changelog").unwrap_or(message)),
            github_release_url: None,
        }])
    }

    async fn fetch_binaries_for_release(
        &self,
        _release: &ValetudoRelease,
    ) -> Result<Vec<ValetudoReleaseBinary>, String> {
        let manifest = self.fetch_manifest().await?;
        let sums = manifest
            .get("sha256sums")
            .and_then(Json::as_object)
            .ok_or("Cannot convert undefined or null to object")?;
        Ok(sums
            .iter()
            .map(|(name, sum)| ValetudoReleaseBinary {
                name: name.clone(),
                sha256sum: text(Some(sum)).unwrap_or_default(),
                download_url: format!("{}{}", Self::ASSET_BASE_URL, Self::binary_path(name)),
            })
            .collect())
    }
}

/// Stands in for a provider type the configuration names but nobody knows.
pub struct NullUpdateProvider;

#[async_trait::async_trait]
impl UpdateProvider for NullUpdateProvider {
    async fn fetch_releases(&self) -> Result<Vec<ValetudoRelease>, String> {
        Ok(Vec::new())
    }

    async fn fetch_binaries_for_release(
        &self,
        _release: &ValetudoRelease,
    ) -> Result<Vec<ValetudoReleaseBinary>, String> {
        Ok(Vec::new())
    }
}

/// The provider for a configured type, or `None` for an unknown one.
pub fn provider_for(type_: &str, http: Arc<dyn HttpClient>) -> Option<Arc<dyn UpdateProvider>> {
    match type_ {
        GithubValetudoUpdateProvider::TYPE => {
            Some(Arc::new(GithubValetudoUpdateProvider::new(http)))
        }
        GithubValetudoNightlyUpdateProvider::TYPE => {
            Some(Arc::new(GithubValetudoNightlyUpdateProvider::new(http)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::testing::FakeHttpClient;
    use super::*;
    use serde_json::json;

    fn releases() -> Json {
        json!([
            {"tag_name": "2026.09.0", "published_at": "2026-09-01T10:00:00Z", "body": "nine",
             "prerelease": false, "draft": false, "url": "https://api.example/releases/9"},
            {"tag_name": "2026.11.0-rc1", "published_at": "2026-10-20T10:00:00Z", "body": "rc",
             "prerelease": true, "draft": false, "url": "https://api.example/releases/rc"},
            {"tag_name": "2026.10.0", "published_at": "2026-10-01T10:00:00Z", "body": "ten",
             "prerelease": false, "draft": false, "url": "https://api.example/releases/10"},
            {"tag_name": "draft", "published_at": "2026-12-01T10:00:00Z", "body": "",
             "prerelease": false, "draft": true, "url": "https://api.example/releases/d"}
        ])
    }

    #[tokio::test]
    async fn github_releases_are_filtered_and_sorted() {
        let http = Arc::new(FakeHttpClient::default());
        http.respond(
            GithubValetudoUpdateProvider::RELEASES_URL,
            releases().to_string(),
        );
        let provider = GithubValetudoUpdateProvider::new(http.clone());
        let found = provider.fetch_releases().await.unwrap();
        let versions: Vec<&str> = found.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["2026.10.0", "2026.09.0"]);
        assert_eq!(found[0].changelog.as_deref(), Some("ten"));
        assert_eq!(
            found[0].release_timestamp_iso().as_deref(),
            Some("2026-10-01T10:00:00.000Z")
        );
        assert_eq!(provider.current_version(), tools::valetudo_version());

        http.respond(
            GithubValetudoUpdateProvider::RELEASES_URL,
            r#"{"message": "rate limited"}"#,
        );
        assert_eq!(
            provider.fetch_releases().await,
            Err("GithubValetudoUpdateProvider: Received invalid releases response".into())
        );
    }

    #[tokio::test]
    async fn github_binaries_come_with_manifest_checksums() {
        let http = Arc::new(FakeHttpClient::default());
        let provider = GithubValetudoUpdateProvider::new(http.clone());
        let release =
            GithubValetudoUpdateProvider::parse_release_overview(releases().as_array().unwrap())
                .remove(0);
        http.respond(
            "https://api.example/releases/10",
            json!({"assets": [
                {"name": "valetudo-armv7", "browser_download_url": "https://dl.example/armv7"},
                {"name": MANIFEST_NAME, "browser_download_url": "https://dl.example/manifest"},
                {"name": "valetudo-aarch64", "browser_download_url": "https://dl.example/aarch64"}
            ]})
            .to_string(),
        );
        http.respond(
            "https://dl.example/manifest",
            json!({"version": "2026.10.0", "sha256sums": {"valetudo-armv7": "abc"}}).to_string(),
        );
        assert_eq!(
            provider.fetch_binaries_for_release(&release).await.unwrap(),
            vec![
                ValetudoReleaseBinary {
                    name: "valetudo-armv7".into(),
                    sha256sum: "abc".into(),
                    download_url: "https://dl.example/armv7".into()
                },
                ValetudoReleaseBinary {
                    name: "valetudo-aarch64".into(),
                    sha256sum: String::new(),
                    download_url: "https://dl.example/aarch64".into()
                },
            ]
        );

        // A manifest for another version is rejected.
        http.respond(
            "https://dl.example/manifest",
            json!({"version": "2026.09.0", "sha256sums": {}}).to_string(),
        );
        assert_eq!(
            provider.fetch_binaries_for_release(&release).await,
            Err(format!(
                "GithubValetudoUpdateProvider: Invalid {MANIFEST_NAME}"
            ))
        );
        // So are a release without a manifest and one without a URL.
        http.respond("https://api.example/releases/10", r#"{"assets": []}"#);
        assert_eq!(
            provider.fetch_binaries_for_release(&release).await,
            Err(format!(
                "GithubValetudoUpdateProvider: Missing {MANIFEST_NAME}"
            ))
        );
        let no_url = ValetudoRelease {
            github_release_url: None,
            ..release
        };
        assert_eq!(
            provider.fetch_binaries_for_release(&no_url).await,
            Err("Missing Github Release URL in Release Metadata".into())
        );
    }

    #[tokio::test]
    async fn nightly_release_prefers_the_manifest() {
        let http = Arc::new(FakeHttpClient::default());
        let provider = GithubValetudoNightlyUpdateProvider::new(http.clone());
        let manifest_url = format!(
            "{}{MANIFEST_NAME}",
            GithubValetudoNightlyUpdateProvider::ASSET_BASE_URL
        );
        http.respond(
            GithubValetudoNightlyUpdateProvider::REPO_URL,
            json!({"commit": {"sha": "abc123", "commit": {
                "message": "nightly", "committer": {"date": "2026-12-09T03:00:00Z"}}}})
            .to_string(),
        );
        // Without a manifest the branch's commit describes the release.
        let from_branch = provider.fetch_releases().await.unwrap();
        assert_eq!(from_branch[0].version, "abc123");
        assert_eq!(from_branch[0].changelog.as_deref(), Some("nightly"));

        http.respond(
            &manifest_url,
            json!({"version": "def456", "changelog": "many things",
                "sha256sums": {"valetudo-aarch64": "1", "valetudo-riscv": "2"}})
            .to_string(),
        );
        let from_manifest = provider.fetch_releases().await.unwrap();
        assert_eq!(from_manifest[0].version, "def456");
        assert_eq!(from_manifest[0].changelog.as_deref(), Some("many things"));
        assert_eq!(provider.current_version(), tools::commit_id());

        let binaries = provider
            .fetch_binaries_for_release(&from_manifest[0])
            .await
            .unwrap();
        assert_eq!(
            binaries[0].download_url,
            "https://raw.githubusercontent.com/Hypfer/valetudo-nightly-builds/master/aarch64/valetudo"
        );
        assert_eq!(binaries[0].sha256sum, "1");
        assert!(binaries[1].download_url.ends_with("/undefined"));

        http.respond(
            GithubValetudoNightlyUpdateProvider::REPO_URL,
            r#"{"commit": {}}"#,
        );
        assert_eq!(
            provider.fetch_releases().await,
            Err("GithubValetudoNightlyUpdateProvider: Received invalid branch response".into())
        );
    }

    #[tokio::test]
    async fn unknown_provider_types_have_no_provider() {
        let http = Arc::new(FakeHttpClient::default());
        assert!(provider_for("github", http.clone()).is_some());
        assert!(provider_for("github_nightly", http.clone()).is_some());
        assert!(provider_for("gitlab", http).is_none());
        assert_eq!(NullUpdateProvider.fetch_releases().await, Ok(vec![]));
    }
}
