//! Whether a newer Kuro has been published, from its releases on GitHub, and its setup.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use sha2::{Digest, Sha256};

use crate::http::{ApiError, Http, OnBytes, Result, Throttle, check, read_limited_with, stream_limited_with};

/// Where Kuro is published.
pub const REPOSITORY: &str = "Simdrom/kuro";

/// Where a release's files are, before GitHub sends the download elsewhere.
const DOWNLOADS: &str = "https://github.com/Simdrom/kuro/releases/download/";
/// The only hosts a release file is fetched from: GitHub and the storage it redirects to.
const HOSTS: [&str; 3] =
    ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];
/// A setup is a few megabytes; anything far larger is not one.
const MAX_SETUP: usize = 128 * 1024 * 1024;

/// A published version of Kuro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Release {
    /// `x.y.z`, without the `v` of the tag.
    pub version: String,
    /// The release page, where the setup is downloaded.
    pub url: String,
    /// The Windows setup's download address; empty when the release has none.
    #[serde(default)]
    pub setup: String,
    /// The `SHA256SUMS` file the setup is checked against; empty when the release has none.
    #[serde(default)]
    pub sums: String,
}

impl Release {
    /// The setup's file name, as the release workflow names it.
    pub fn setup_name(&self) -> String {
        format!("kuro-{}-windows-x64-setup.exe", self.version)
    }

    /// Whether the setup can be downloaded and checked.
    pub fn installable(&self) -> bool {
        !self.setup.is_empty() && !self.sums.is_empty()
    }
}

#[derive(Clone)]
pub struct Updates {
    http: Http,
    base: String,
    throttle: Throttle,
}

impl Updates {
    /// Asks GitHub with a client of its own, which follows no redirects.
    pub fn new() -> Result<Self> {
        let agent = format!("Kuro/{}", env!("CARGO_PKG_VERSION"));
        Ok(Self::with_endpoint(Http::strict(&agent)?, "https://api.github.com"))
    }

    pub fn with_endpoint(http: Http, base: &str) -> Self {
        Self {
            http,
            base: base.trim_end_matches('/').into(),
            throttle: Throttle::new(std::time::Duration::ZERO),
        }
    }

    /// The newest release: GitHub never names a draft or a pre-release the latest.
    pub async fn latest(&self) -> Result<Release> {
        let url = format!("{}/repos/{REPOSITORY}/releases/latest", self.base);
        let req = self
            .http
            .client()
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        let v: Value = self.http.json(req, &self.throttle).await?;
        parse(&v)
    }

    /// The release's setup, refused unless its SHA-256 matches the one in `SHA256SUMS`.
    pub async fn download_setup(&self, r: &Release) -> Result<Vec<u8>> {
        self.download_setup_with(r, &|_, _| {}).await
    }

    /// [`Updates::download_setup`], telling `on_bytes` how far the setup itself has come.
    pub async fn download_setup_with(&self, r: &Release, on_bytes: &OnBytes<'_>) -> Result<Vec<u8>> {
        if !r.installable() {
            return Err(ApiError::Unavailable);
        }
        let sums = String::from_utf8(self.fetch(&r.sums, 64 * 1024).await?)
            .map_err(|_| ApiError::Decode("SHA256SUMS is not text".into()))?;
        let name = r.setup_name();
        let want =
            sum_for(&sums, &name).ok_or_else(|| ApiError::Decode(format!("no checksum for {name}")))?;
        let res = self.get_following(&r.setup).await?;
        let bytes = read_limited_with(res, MAX_SETUP, on_bytes).await?;
        if hex(&Sha256::digest(&bytes)) != want {
            return Err(ApiError::Decode("the setup's checksum does not match".into()));
        }
        Ok(bytes)
    }

    /// Streams the release's setup to `dest` via a sibling `.part` file, verifying its
    /// SHA-256 incrementally before renaming it into place.
    pub async fn download_setup_to_with(
        &self,
        r: &Release,
        dest: &Path,
        on_bytes: &OnBytes<'_>,
    ) -> Result<()> {
        if !r.installable() {
            return Err(ApiError::Unavailable);
        }
        let sums = String::from_utf8(self.fetch(&r.sums, 64 * 1024).await?)
            .map_err(|_| ApiError::Decode("SHA256SUMS is not text".into()))?;
        let name = r.setup_name();
        let want =
            sum_for(&sums, &name).ok_or_else(|| ApiError::Decode(format!("no checksum for {name}")))?;
        let res = self.get_following(&r.setup).await?;
        let part = dest.with_extension("part");
        let mut file =
            std::fs::File::create(&part).map_err(|e| ApiError::Service(format!("create setup: {e}")))?;
        let mut hasher = Sha256::new();
        let streamed = stream_limited_with(res, MAX_SETUP, on_bytes, |chunk| {
            file.write_all(chunk).map_err(|e| ApiError::Service(format!("write setup: {e}")))?;
            hasher.update(chunk);
            Ok(())
        })
        .await;
        if let Err(e) = streamed {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        if let Err(e) = file.flush() {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err(ApiError::Service(format!("flush setup: {e}")));
        }
        drop(file);
        if hex(&hasher.finalize()) != want {
            let _ = std::fs::remove_file(&part);
            return Err(ApiError::Decode("the setup's checksum does not match".into()));
        }
        if let Err(e) = std::fs::rename(&part, dest) {
            let _ = std::fs::remove_file(&part);
            return Err(ApiError::Service(format!("save setup: {e}")));
        }
        Ok(())
    }

    /// Follows GitHub's redirects by hand, so only its own hosts are ever reached.
    async fn fetch(&self, url: &str, max: usize) -> Result<Vec<u8>> {
        let res = self.get_following(url).await?;
        read_limited_with(res, max, &|_, _| {}).await
    }

    async fn get_following(&self, url: &str) -> Result<reqwest::Response> {
        let mut url = url.to_owned();
        for _ in 0..5 {
            if !self.allowed(&url) {
                return Err(ApiError::Blocked);
            }
            let req = self.http.client().get(&url).timeout(Duration::from_secs(600));
            let res = self.http.send(req, &self.throttle).await?;
            if res.status().is_redirection() && res.status() != StatusCode::NOT_MODIFIED {
                let next =
                    res.headers().get("location").and_then(|v| v.to_str().ok()).ok_or(ApiError::Blocked)?;
                url = res.url().join(next).map_err(|_| ApiError::Blocked)?.to_string();
                continue;
            }
            return check(res);
        }
        Err(ApiError::Blocked)
    }

    fn allowed(&self, url: &str) -> bool {
        // Only test clients reach plain HTTP, on a mock server.
        if self.http.allows_plain_http() {
            return true;
        }
        url::Url::parse(url)
            .is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| HOSTS.contains(&h)))
    }
}

/// The checksum `sha256sum` wrote for `name`, in lower case.
fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse(v: &Value) -> Result<Release> {
    let tag = v["tag_name"].as_str().ok_or_else(|| ApiError::Decode("no tag".into()))?;
    let version = tag.trim_start_matches('v');
    if parse_version(version).is_none() {
        return Err(ApiError::Decode(format!("not a version: {tag}")));
    }
    // Only Kuro's own release pages are ever opened.
    let page = format!("https://github.com/{REPOSITORY}/releases/");
    let url = v["html_url"].as_str().filter(|u| u.starts_with(&page)).ok_or(ApiError::Blocked)?;
    // Files only from this release's own download folder.
    let folder = format!("{DOWNLOADS}{tag}/");
    let asset = |name: &str| {
        v["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["name"].as_str() == Some(name))
            .find_map(|a| a["browser_download_url"].as_str().filter(|u| u.starts_with(&folder)))
            .unwrap_or_default()
            .to_owned()
    };
    let mut r = Release { version: version.to_owned(), url: url.to_owned(), ..Release::default() };
    r.setup = asset(&r.setup_name());
    r.sums = asset("SHA256SUMS");
    Ok(r)
}

fn parse_version(v: &str) -> Option<[u64; 3]> {
    let mut parts = v.split('.').map(|p| p.parse::<u64>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// Whether `latest` is a later version than `current`; false when either is not `x.y.z`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{header, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.6.0", "0.6.0"));
        assert!(!is_newer("0.5.1", "0.6.0"));
        assert!(!is_newer("0.7", "0.6.0"));
        assert!(!is_newer("0.7.0-beta", "0.6.0"));
    }

    #[tokio::test]
    async fn reads_the_latest_release() {
        let s = MockServer::start().await;
        Mock::given(path("/repos/Simdrom/kuro/releases/latest"))
            .and(header("Accept", "application/vnd.github+json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "tag_name": "v0.7.0",
                "html_url": "https://github.com/Simdrom/kuro/releases/tag/v0.7.0",
                "draft": false,
            })))
            .mount(&s)
            .await;
        let u = Updates::with_endpoint(Http::strict_for_tests("Kuro/test").unwrap(), &s.uri());
        let r = u.latest().await.unwrap();
        assert_eq!(r.version, "0.7.0");
        assert_eq!(r.url, "https://github.com/Simdrom/kuro/releases/tag/v0.7.0");
        assert!(!r.installable(), "a release without files has no setup");
    }

    #[test]
    fn finds_the_setup_and_its_checksums() {
        let dl = "https://github.com/Simdrom/kuro/releases/download/v1.2.0/";
        let r = parse(&json!({
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/Simdrom/kuro/releases/tag/v1.2.0",
            "assets": [
                {"name": "kuro-1.2.0-windows-x64.zip", "browser_download_url": format!("{dl}kuro-1.2.0-windows-x64.zip")},
                {"name": "kuro-1.2.0-windows-x64-setup.exe", "browser_download_url": format!("{dl}kuro-1.2.0-windows-x64-setup.exe")},
                {"name": "SHA256SUMS", "browser_download_url": "https://evil.example/SHA256SUMS"},
            ],
        }))
        .unwrap();
        assert_eq!(r.setup, format!("{dl}kuro-1.2.0-windows-x64-setup.exe"));
        assert_eq!(r.sums, "", "files from elsewhere are ignored");
        assert!(!r.installable());
    }

    #[test]
    fn reads_sha256sum_lines() {
        let a = "a".repeat(64);
        let sums = format!(
            "{}  kuro-1.0.0-windows-x64.zip\n{a} *kuro-1.0.0-windows-x64-setup.exe\n",
            "b".repeat(64)
        );
        assert_eq!(sum_for(&sums, "kuro-1.0.0-windows-x64-setup.exe"), Some(a));
        assert_eq!(sum_for(&sums, "other.exe"), None);
        assert_eq!(sum_for("xyz  kuro.exe", "kuro.exe"), None);
    }

    fn release_at(s: &MockServer) -> Release {
        Release {
            version: "1.0.0".into(),
            url: String::new(),
            setup: format!("{}/dl/setup", s.uri()),
            sums: format!("{}/dl/SHA256SUMS", s.uri()),
        }
    }

    async fn serve(s: &MockServer, setup: &[u8], sum_of: &[u8]) {
        let sums = format!("{}  kuro-1.0.0-windows-x64-setup.exe\n", hex(&Sha256::digest(sum_of)));
        Mock::given(path("/dl/SHA256SUMS"))
            .respond_with(ResponseTemplate::new(200).set_body_string(sums))
            .mount(s)
            .await;
        // GitHub sends release files on to its storage.
        Mock::given(path("/dl/setup"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/storage/setup"))
            .mount(s)
            .await;
        Mock::given(path("/storage/setup"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(setup))
            .mount(s)
            .await;
    }

    #[tokio::test]
    async fn downloads_a_setup_that_matches_its_checksum() {
        let s = MockServer::start().await;
        serve(&s, b"setup bytes", b"setup bytes").await;
        let u = Updates::with_endpoint(Http::strict_for_tests("Kuro/test").unwrap(), &s.uri());
        assert_eq!(u.download_setup(&release_at(&s)).await.unwrap(), b"setup bytes");
    }

    #[tokio::test]
    async fn streams_a_setup_to_disk_and_verifies_checksum() {
        let s = MockServer::start().await;
        serve(&s, b"setup bytes", b"setup bytes").await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("setup.exe");
        let u = Updates::with_endpoint(Http::strict_for_tests("Kuro/test").unwrap(), &s.uri());
        u.download_setup_to_with(&release_at(&s), &dest, &|_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"setup bytes");
        assert!(!dest.with_extension("part").exists());
    }

    #[tokio::test]
    async fn refuses_a_streamed_setup_and_removes_part_file() {
        let s = MockServer::start().await;
        serve(&s, b"tampered", b"setup bytes").await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("setup.exe");
        let u = Updates::with_endpoint(Http::strict_for_tests("Kuro/test").unwrap(), &s.uri());
        assert!(matches!(
            u.download_setup_to_with(&release_at(&s), &dest, &|_, _| {}).await,
            Err(ApiError::Decode(_))
        ));
        assert!(!dest.exists());
        assert!(!dest.with_extension("part").exists());
    }

    #[tokio::test]
    async fn refuses_a_setup_that_does_not_match() {
        let s = MockServer::start().await;
        serve(&s, b"tampered", b"setup bytes").await;
        let u = Updates::with_endpoint(Http::strict_for_tests("Kuro/test").unwrap(), &s.uri());
        assert!(matches!(u.download_setup(&release_at(&s)).await, Err(ApiError::Decode(_))));
    }

    #[test]
    fn only_github_hosts_are_reached() {
        let u = Updates::new().unwrap();
        assert!(u.allowed("https://github.com/Simdrom/kuro/releases/download/v1.0.0/SHA256SUMS"));
        assert!(u.allowed("https://release-assets.githubusercontent.com/x?sig=1"));
        assert!(!u.allowed("http://github.com/x"));
        assert!(!u.allowed("https://github.com.evil.example/x"));
    }

    #[test]
    fn refuses_other_pages_and_odd_tags() {
        let page = "https://github.com/Simdrom/kuro/releases/tag/v1.0.0";
        assert_eq!(
            parse(&json!({"tag_name": "v1.0.0", "html_url": "https://evil.example/x"})),
            Err(ApiError::Blocked)
        );
        assert!(parse(&json!({"tag_name": "nightly", "html_url": page})).is_err());
        assert!(parse(&json!({"html_url": page})).is_err());
    }
}
