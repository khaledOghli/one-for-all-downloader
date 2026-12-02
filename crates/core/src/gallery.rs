//! Optional adapter around gallery-dl: picture posts, albums and galleries.

use crate::error::{ErrorCode, classify};
use crate::model::{Collection, CollectionSource, Entry, EntryKind};
use crate::sniff::kind_of;
use crate::tools::{Tool, Tools};
use crate::ytdlp::{Env, set_cookies, set_proxy};
use crate::{Error, Result, process};
use serde_json::Value;
use std::time::Duration;
use url::Url;

const MAX: usize = 200;

pub async fn resolve(tools: &Tools, env: &Env, url: &Url) -> Result<Collection> {
    let v = list(tools, env, url).await?;
    // Profiles often only point at their media tab.
    let next = v.as_array().filter(|a| a.iter().all(|m| m[0] == 6)).and_then(|a| a.first()).and_then(|m| Url::parse(m[1].as_str()?).ok());
    match next.filter(|n| matches!(n.scheme(), "http" | "https") && n != url) {
        Some(n) => parse(&list(tools, env, &n).await?, url),
        None => parse(&v, url),
    }
}

async fn list(tools: &Tools, env: &Env, url: &Url) -> Result<Value> {
    let mut cmd = process::command(&tools.require(Tool::GalleryDl)?);
    cmd.args(["--config-ignore", "--no-input", "-q", "-j", "--range", &format!("1-{MAX}")]);
    set_cookies(&mut cmd, env);
    set_proxy(&mut cmd, env);
    cmd.arg("--").arg(url.as_str());
    let (_, out, err) = process::capture(cmd, Duration::from_secs(60), 32 << 20).await?;
    serde_json::from_slice(&out).map_err(|_| classify(&err))
}

fn parse(v: &Value, url: &Url) -> Result<Collection> {
    let mut title = None;
    let mut error = None;
    let mut entries = Vec::new();
    for msg in v.as_array().into_iter().flatten() {
        let text = |m: &Value, keys: &[&str]| {
            keys.iter().find_map(|k| m[*k].as_str()).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(160).collect::<String>())
        };
        match msg[0].as_i64() {
            Some(2) => title = title.or_else(|| text(&msg[1], &["title", "content", "description"])),
            Some(3) => {
                let (Some(raw), meta) = (msg[1].as_str(), &msg[2]) else {
                    continue;
                };
                let (target, video) = raw.strip_prefix("ytdl:").map_or((raw, false), |t| (t, true));
                let Ok(u) = Url::parse(target) else { continue };
                if !matches!(u.scheme(), "http" | "https") || entries.len() >= MAX {
                    continue;
                }
                let ext = meta["extension"].as_str().unwrap_or_default();
                let kind =
                    if video { EntryKind::Media } else { kind_of(&format!("x.{ext}")).or_else(|| kind_of(u.path())).unwrap_or(EntryKind::Image) };
                let name = text(meta, &["filename"]).map(|n| if ext.is_empty() { n } else { format!("{n}.{ext}") });
                entries.push(Entry {
                    title: text(meta, &["title"]).or(name).unwrap_or_else(|| target.into()),
                    thumbnail: (kind == EntryKind::Image).then(|| target.to_string()),
                    url: target.into(),
                    kind,
                    duration: None,
                    uploader: text(meta, &["username", "uploader", "author"]),
                    item: None,
                });
            }
            Some(-1) => error = error.or_else(|| text(&msg[1], &["message"])),
            _ => {}
        }
    }
    if let Some(e) = error.filter(|_| entries.is_empty()) {
        return Err(classify(&e));
    }
    if entries.is_empty() {
        return Err(Error::download(ErrorCode::Unsupported, "No pictures were found there"));
    }
    let host = url.host_str().unwrap_or("Web").trim_start_matches("www.").to_string();
    Ok(Collection { url: url.to_string(), title: title.unwrap_or_else(|| host.clone()), site: host, source: CollectionSource::Page, entries })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_messages() {
        let v = json!([
            [2, {"title": "Album"}],
            [3, "https://i.x/1.jpg", {"extension": "jpg", "filename": "1", "username": "me"}],
            [3, "ytdl:https://v.x/clip", {"extension": "mp4"}],
            [3, "text:hello", {}],
            [6, "https://x/other", {}]
        ]);
        let c = parse(&v, &Url::parse("https://www.x.com/a").unwrap()).unwrap();
        let got: Vec<_> = c.entries.iter().map(|e| (e.title.as_str(), e.kind)).collect();
        assert_eq!(got, [("1.jpg", EntryKind::Image), ("https://v.x/clip", EntryKind::Media)]);
        assert_eq!((c.title.as_str(), c.site.as_str()), ("Album", "x.com"));
        assert!(parse(&json!([[-1, {"error": "x"}]]), &Url::parse("https://x.com").unwrap()).is_err());
    }
}
