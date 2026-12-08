//! Whether a newer version of the app is out. The website keeps one small file that says which
//! version is the newest; the apps read it once a day and send nothing about the person.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Written by `release.sh` with every release.
pub const LATEST: &str = "https://one-for-all-app.vercel.app/latest.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Latest {
    pub version: String,
    /// The page where it is downloaded.
    pub page: String,
}

/// The newest version, if it is newer than `current`. Any failure counts as "nothing newer".
pub async fn newer_than(current: &str) -> Option<Latest> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("OneForAll/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    let body = client.get(LATEST).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    let latest: Latest = serde_json::from_slice(&body).ok()?;
    (is_newer(&latest.version, current) && latest.page.starts_with("https://one-for-all-app.vercel.app/")).then_some(latest)
}

/// Compares dotted version numbers: 1.10 is newer than 1.9, and 1.1 equals 1.1.0.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u64>> { v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect() };
    let (Some(mut a), Some(mut b)) = (parts(candidate), parts(current)) else { return false };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.3"));
        assert!(is_newer("v2.0", "1.99.99"));
        assert!(!is_newer("1.1", "1.1.0"));
        assert!(!is_newer("1.0.0", "1.0.1"));
        assert!(!is_newer("garbage", "1.0.0"));
        assert!(!is_newer("1.2.0", "nonsense"));
    }
}
