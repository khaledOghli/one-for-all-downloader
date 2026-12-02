//! Finds every downloadable thing on an ordinary web page. This is what makes
//! sites without a dedicated extractor work.

use crate::error::ErrorCode;
use crate::model::{Collection, CollectionSource, Entry, EntryKind};
use crate::{Error, Result, net::Clients};
use futures_util::StreamExt;
use regex::Regex;
use scraper::{Html, Selector};
use std::collections::HashSet;
use std::sync::LazyLock;
use url::Url;

const MAX_PAGE: usize = 8 << 20;

pub async fn sniff(clients: &Clients, url: &Url, max: usize) -> Result<Collection> {
    let res = clients.page.get(url.clone()).header("accept", "text/html,application/xhtml+xml,*/*;q=0.8").send().await?;
    if !res.status().is_success() {
        return Err(Error::download(ErrorCode::Unavailable, format!("The page could not be opened (HTTP {})", res.status().as_u16())));
    }
    let base = res.url().clone();
    let mut body = Vec::new();
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
        if body.len() > MAX_PAGE {
            body.truncate(MAX_PAGE);
            break;
        }
    }
    let html = String::from_utf8_lossy(&body).into_owned();
    let found = tokio::task::spawn_blocking(move || extract(&html, &base, max)).await.map_err(std::io::Error::other)?;
    if found.entries.is_empty() {
        return Err(Error::download(ErrorCode::Unsupported, "No video, audio, pictures or files were found on that page"));
    }
    Ok(Collection { url: url.to_string(), ..found })
}

pub fn kind_of(path: &str) -> Option<EntryKind> {
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "svg" | "bmp" | "tif" | "tiff" | "heic" => EntryKind::Image,
        "mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi" | "ogv" => EntryKind::Video,
        "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" | "wav" => EntryKind::Audio,
        "m3u8" | "mpd" => EntryKind::Media,
        "pdf" | "epub" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" => EntryKind::Document,
        "zip" | "rar" | "7z" | "gz" | "xz" | "bz2" | "tar" | "dmg" | "exe" | "msi" | "pkg" | "apk" | "iso" | "deb" => EntryKind::Archive,
        _ => return None,
    })
}

struct Finder<'a> {
    base: &'a Url,
    seen: HashSet<String>,
    entries: Vec<Entry>,
    max: usize,
}

impl Finder<'_> {
    fn add(&mut self, raw: &str, fallback: Option<EntryKind>, title: Option<&str>) {
        if self.entries.len() >= self.max {
            return;
        }
        let Ok(mut url) = self.base.join(raw.trim()) else {
            return;
        };
        url.set_fragment(None);
        if !matches!(url.scheme(), "http" | "https") {
            return;
        }
        // "/wiki/File:Cat.jpg" and friends are pages about a file, not the file.
        let looks_like_page = fallback.is_none() && url.path().rsplit('/').next().is_some_and(|s| s.contains(':'));
        let Some(kind) = kind_of(url.path()).filter(|_| !looks_like_page).or(fallback) else {
            return;
        };
        if !self.seen.insert(url.to_string()) {
            return;
        }
        let name = url.path_segments().and_then(|mut s| s.next_back()).filter(|s| !s.is_empty()).unwrap_or("file");
        let title = title.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(name);
        self.entries.push(Entry {
            title: title.chars().take(160).collect(),
            kind,
            duration: None,
            thumbnail: (kind == EntryKind::Image).then(|| url.to_string()),
            uploader: url.host_str().map(str::to_string),
            url: url.into(),
            item: None,
        });
    }
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("selectors are literals covered by tests")
}

static META: LazyLock<Selector> = LazyLock::new(|| sel("meta[property], meta[name]"));
static TITLE: LazyLock<Selector> = LazyLock::new(|| sel("title"));
static BASE: LazyLock<Selector> = LazyLock::new(|| sel("base[href]"));
static MEDIA: LazyLock<Selector> = LazyLock::new(|| sel("video, audio, video source, audio source"));
static IMAGES: LazyLock<Selector> = LazyLock::new(|| sel("img, picture source"));
static LINKS: LazyLock<Selector> = LazyLock::new(|| sel("a[href]"));
static EMBEDS: LazyLock<Selector> = LazyLock::new(|| sel("iframe[src], iframe[data-src]"));
static STREAMS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"https?:(?:\\?/){2}[^\s"'<>\\]+(?:\\/[^\s"'<>\\]+)*\.(?:m3u8|mpd|mp4|webm|mp3|m4a)(?:\?[^\s"'<>\\]*)?"#)
        .expect("pattern is a literal covered by tests")
});
const PLAYERS: &[&str] = &[
    "youtube.com/embed",
    "youtube-nocookie.com/embed",
    "player.vimeo.com",
    "dailymotion.com/embed",
    "soundcloud.com/player",
    "streamable.com",
    "player.twitch.tv",
    "facebook.com/plugins/video",
    "tiktok.com/embed",
    "bandcamp.com/EmbeddedPlayer",
];

fn extract(html: &str, base: &Url, max: usize) -> Collection {
    let doc = Html::parse_document(html);
    let base = doc.select(&BASE).next().and_then(|b| b.attr("href")).and_then(|h| base.join(h).ok()).unwrap_or_else(|| base.clone());
    let title =
        doc.select(&TITLE).next().map(|t| t.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
    let mut f = Finder { base: &base, seen: HashSet::new(), entries: Vec::new(), max };

    for e in doc.select(&EMBEDS) {
        if let Some(src) = e.attr("src").or_else(|| e.attr("data-src"))
            && PLAYERS.iter().any(|p| src.contains(p))
        {
            f.add(src, Some(EntryKind::Media), e.attr("title"));
        }
    }
    for e in doc.select(&MEDIA) {
        let is_audio = e.value().name() == "audio" || e.parent().and_then(|p| p.value().as_element()).is_some_and(|p| p.name() == "audio");
        for src in ["src", "data-src"].iter().filter_map(|a| e.attr(a)).filter(|s| !s.is_empty()) {
            f.add(src, Some(if is_audio { EntryKind::Audio } else { EntryKind::Video }), None);
        }
    }
    for e in doc.select(&META) {
        let key = e.attr("property").or_else(|| e.attr("name")).unwrap_or_default();
        let kind = match key {
            "og:video" | "og:video:url" | "og:video:secure_url" | "twitter:player:stream" => None,
            "og:audio" | "og:audio:url" => Some(EntryKind::Audio),
            "og:image" | "og:image:url" | "og:image:secure_url" | "twitter:image" => Some(EntryKind::Image),
            _ => continue,
        };
        if let Some(c) = e.attr("content") {
            f.add(c, kind, None);
        }
    }
    for m in STREAMS.find_iter(html) {
        f.add(&m.as_str().replace("\\/", "/").replace("&amp;", "&"), None, None);
    }
    for e in doc.select(&LINKS) {
        let text = e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        f.add(e.attr("href").unwrap_or_default(), None, Some(&text));
    }
    for e in doc.select(&IMAGES) {
        let alt = e.attr("alt");
        let best = ["srcset", "data-srcset"].iter().filter_map(|a| e.attr(a)).find_map(largest);
        let src = best.or_else(|| {
            ["data-original", "data-full", "data-src", "src"]
                .iter()
                .filter_map(|a| e.attr(a))
                .find(|s| !s.is_empty() && !s.starts_with("data:"))
                .map(str::to_string)
        });
        if let Some(src) = src {
            f.add(&src, Some(EntryKind::Image), alt);
        }
    }
    let host = base.host_str().unwrap_or("Web").trim_start_matches("www.").to_string();
    Collection { url: base.to_string(), title: title.unwrap_or_else(|| host.clone()), site: host, source: CollectionSource::Page, entries: f.entries }
}

/// The biggest candidate in a srcset.
fn largest(srcset: &str) -> Option<String> {
    srcset
        .split(", ")
        .filter_map(|c| {
            let mut p = c.trim().trim_end_matches(',').split_whitespace();
            let url = p.next()?;
            let size = p.next().and_then(|d| d.trim_end_matches(['w', 'x']).parse::<f64>().ok()).unwrap_or(1.0);
            (!url.starts_with("data:")).then(|| (url.to_string(), size))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(u, _)| u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_everything_once() {
        let html = r#"<html><head><title> My
            page </title><meta property="og:image" content="/cover.jpg"><meta property="og:video" content="https://cdn.x/v.mp4"></head>
            <body><video src="a.mp4"><source src="/b.webm"></video><audio><source src="/s"></audio>
            <img src="data:image/gif;base64,x" data-src="/lazy.png" alt="Lazy"><img srcset="/s.jpg 100w, /l.jpg 900w" src="/s.jpg">
            <a href="/doc.pdf#p2">The  report</a><a href="/doc.pdf">again</a><a href="/about">x</a><a href="javascript:alert(1)">x</a><a href="/wiki/File:Cat.jpg">page</a>
            <iframe src="https://www.youtube.com/embed/abc" title="Clip"></iframe><iframe src="https://ads.example/x"></iframe>
            <script>var x={"u":"https:\/\/cdn.x\/hls\/master.m3u8?a=1"}</script></body></html>"#;
        let c = extract(html, &Url::parse("https://www.site.com/p/").unwrap(), 100);
        let got: Vec<_> = c.entries.iter().map(|e| (e.url.as_str(), e.kind)).collect();
        for want in [
            ("https://www.site.com/p/a.mp4", EntryKind::Video),
            ("https://www.site.com/b.webm", EntryKind::Video),
            ("https://www.site.com/s", EntryKind::Audio),
            ("https://www.site.com/lazy.png", EntryKind::Image),
            ("https://www.site.com/l.jpg", EntryKind::Image),
            ("https://www.site.com/cover.jpg", EntryKind::Image),
            ("https://www.site.com/doc.pdf", EntryKind::Document),
            ("https://www.youtube.com/embed/abc", EntryKind::Media),
            ("https://cdn.x/hls/master.m3u8?a=1", EntryKind::Media),
            ("https://cdn.x/v.mp4", EntryKind::Video),
        ] {
            assert!(got.contains(&want), "missing {want:?} in {got:#?}");
        }
        assert_eq!(got.len(), 10, "{got:#?}");
        assert_eq!((c.title.as_str(), c.site.as_str()), ("My page", "site.com"));
    }

    #[test]
    fn respects_limit() {
        let html: String = (0..50).map(|i| format!("<img src='/{i}.png'>")).collect();
        assert_eq!(extract(&html, &Url::parse("https://x.com").unwrap(), 10).entries.len(), 10);
    }
}
