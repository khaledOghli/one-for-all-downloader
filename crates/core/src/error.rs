//! Error type shared by every surface. `code()` is a stable identifier the UI
//! maps to advice; the message is a human-readable sentence.

use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{message}")]
    Download { code: ErrorCode, message: String },
    #[error("{0} is not installed")]
    MissingTool(&'static str),
    #[error("That download no longer exists")]
    NotFound,
    #[error("This address is not allowed here")]
    Blocked,
    #[error("{0}")]
    Limit(String),
    #[error("Canceled")]
    Canceled,
    #[error("File system error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Unreadable data: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    Invalid,
    LoginRequired,
    GeoBlocked,
    Drm,
    BotCheck,
    RateLimited,
    Unavailable,
    Unsupported,
    Network,
    MissingTool,
    DiskFull,
    TooLarge,
    Blocked,
    NotFound,
    Limit,
    /// A file that pretends to be something else or is built to do harm.
    Dangerous,
    Unknown,
}

impl Error {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::Invalid(msg.into())
    }

    pub fn download(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Download { code, message: message.into() }
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Invalid(_) => ErrorCode::Invalid,
            Self::Download { code, .. } => *code,
            Self::MissingTool(_) => ErrorCode::MissingTool,
            Self::NotFound => ErrorCode::NotFound,
            Self::Blocked => ErrorCode::Blocked,
            Self::Limit(_) => ErrorCode::Limit,
            Self::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => ErrorCode::DiskFull,
            Self::Http(_) => ErrorCode::Network,
            Self::Canceled | Self::Io(_) | Self::Db(_) | Self::Json(_) => ErrorCode::Unknown,
        }
    }
}

/// Turns the extractor's stderr into a code the UI can give useful advice for.
pub fn classify(stderr: &str) -> Error {
    use ErrorCode::*;
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("The download failed without giving a reason");
    let message = clean(line);
    // The boilerplate after this ("Confirm you are on the latest version") would
    // be taken for a bot check.
    let l = line.split("please report this").next().unwrap_or(line).to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| l.contains(n));

    let code = if has(&["drm"]) {
        Drm
    } else if has(&["is unusual and will be skipped"]) {
        Unsupported
    } else if has(&["not a bot", "captcha", "cloudflare", "confirm you", "ip address is blocked", "blocked by network"]) {
        BotCheck
    } else if has(&["unsupported url", "no video could be found", "no video formats found", "no media found", "there is no video"]) {
        Unsupported
    } else if has(&["available in your country", "geo restrict", "geo-restrict", "not available from your location"]) {
        GeoBlocked
    } else if has(&[
        "private",
        "log in",
        "login",
        "logged",
        "sign in",
        "members-only",
        "cookies",
        "registered users",
        "premium",
        "http error 401",
        "http error 403",
    ]) {
        LoginRequired
    } else if has(&["429", "too many requests", "rate-limit", "rate limit"]) {
        RateLimited
    } else if has(&["larger than max-filesize"]) {
        TooLarge
    } else if has(&["no space left", "disk full"]) {
        DiskFull
    } else if has(&["ffmpeg is not installed", "ffmpeg not found", "ffprobe and ffmpeg"]) {
        MissingTool
    } else if has(&["unavailable", "removed", "404", "410", "400", "does not exist", "not found"]) {
        Unavailable
    } else if has(&["timed out", "timeout", "connection", "unable to download", "resolve", "network", "ssl"]) {
        Network
    } else {
        Unknown
    };
    let technical = ["Connection", "urlopen", "Errno", "curl:", "Pool("].iter().any(|t| message.contains(t));
    let http = l.contains("http error");
    let message = if l.contains("unsupported url") {
        "No known player was found on that page".into()
    } else if code == LoginRequired && http {
        "The site refused access".into()
    } else if code == Unavailable && http {
        "There is nothing at that address any more".into()
    } else if has(&["is unusual and will be skipped"]) {
        "The file has an unusual type".into()
    } else if l.contains("ffmpeg exited") {
        "That part could not be fetched from the site".into()
    } else if code == Network && technical {
        if l.contains("resolve") { "There is no site at that address".into() } else { "The site could not be reached".into() }
    } else {
        message
    };
    Error::download(code, message)
}

fn clean(line: &str) -> String {
    let mut s = line.trim();
    s = s.strip_prefix("ERROR:").unwrap_or(s).trim();
    if s.starts_with('[')
        && let Some((_, rest)) = s.split_once("] ")
    {
        s = rest;
        // The site's own number for it says nothing to a person.
        if let Some((id, rest)) = s.split_once(": ")
            && !id.contains(char::is_whitespace)
        {
            s = rest;
        }
    }
    for cut in
        ["; please report", ". Use --cookies", ". Check if this post", ", use the --", ". If it is not, then use", "  See  ", ". See  ", "(caused by"]
    {
        if let Some((head, _)) = s.split_once(cut) {
            s = head;
        }
    }
    s.trim().chars().take(400).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_failures() {
        let cases = [
            ("ERROR: [youtube] x: Private video. Sign in if you've been granted access", ErrorCode::LoginRequired),
            ("ERROR: [youtube] x: Sign in to confirm you’re not a bot.", ErrorCode::BotCheck),
            (
                "ERROR: [x] a: Unable to extract data; please report this issue on https://x , filling out the template. Confirm you are on the latest version using  yt-dlp -U",
                ErrorCode::Unknown,
            ),
            ("ERROR: [x] This video is DRM protected", ErrorCode::Drm),
            ("ERROR: Unsupported URL: https://example.com", ErrorCode::Unsupported),
            ("ERROR: [x] a: HTTP Error 429: Too Many Requests", ErrorCode::RateLimited),
            ("ERROR: [x] a: The uploader has not made this video available in your country", ErrorCode::GeoBlocked),
            ("ERROR: unable to download video data: <urlopen error timed out>", ErrorCode::Network),
        ];
        for (text, code) in cases {
            assert_eq!(classify(text).code(), code, "{text}");
        }
    }

    #[test]
    fn strips_noise_from_messages() {
        let e = classify("WARNING: a\nERROR: [generic] abc: Broken thing; please report this issue on GitHub");
        assert_eq!(e.to_string(), "Broken thing");
    }
}
