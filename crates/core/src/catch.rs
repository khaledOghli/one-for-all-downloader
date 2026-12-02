//! Links copied anywhere on this computer: which of them are meant for this app,
//! and what becomes of them.

use crate::model::{Catch, Caught, CaughtKind, Event, NewJob, Options, Output, Resolved};
use crate::service::{LOCAL_OWNER, Service, parse_link, read, write};
use crate::{Error, Result};
use std::collections::HashSet;
use std::sync::LazyLock;
use url::Url;

/// Sites with a reader of their own, taken from yt-dlp's list.
static SITES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| include_str!("sites.txt").lines().collect());

const FILES: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "flv", "ts", "m3u8", "mpd", "mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "wma", "zip", "rar",
    "7z", "pdf", "epub", "dmg", "iso", "torrent",
];

/// Addresses that work once or let someone in must not be opened behind the
/// person's back.
const PRIVATE: &[&str] = &[
    "login",
    "signin",
    "sign-in",
    "logout",
    "signup",
    "auth",
    "oauth",
    "reset",
    "verify",
    "confirm",
    "invite",
    "token",
    "magic",
    "password",
    "unsubscribe",
    "session",
    "account",
    "settings",
    "checkout",
    "otp",
    "activate",
];

const MAX_CAUGHT: usize = 100;

/// Whether a copied text is a link this app is for. Decided from the text alone,
/// nothing is asked of the site.
pub fn wanted(text: &str) -> Option<Url> {
    let text = text.trim();
    if !(text.starts_with("https://") || text.starts_with("http://")) || text.len() > 2048 {
        return None;
    }
    let url = parse_link(text)?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    let words = |s: &str| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').map(str::to_string).collect::<Vec<_>>();
    let keys: Vec<String> = url.query_pairs().map(|(k, _)| k.to_ascii_lowercase()).collect();
    if words(&path).iter().chain(&keys).any(|w| PRIVATE.contains(&w.as_str())) {
        return None;
    }
    let file = path.rsplit_once('.').is_some_and(|(_, e)| FILES.contains(&e));
    // A front page is not a video.
    let deep = path.trim_matches('/').len() > 1 || url.query().is_some();
    let known =
        std::iter::successors(Some(host.as_str()), |h| h.split_once('.').map(|(_, r)| r)).take_while(|h| h.contains('.')).any(|h| SITES.contains(h));
    (file || known && deep).then_some(url)
}

impl Service {
    pub fn caught(&self) -> Vec<Caught> {
        read(&self.0.caught).clone()
    }

    fn announce_caught(&self) {
        let _ = self.0.events.send(Event::Caught { caught: self.caught() });
    }

    fn change_caught(&self, id: &str, f: impl FnOnce(&mut Caught)) {
        if let Some(c) = write(&self.0.caught).iter_mut().find(|c| c.id == id) {
            f(c);
        }
        self.announce_caught();
    }

    /// Takes a copied text if it is a link worth keeping. Returns its title once it
    /// has been looked up and, when asked for, queued.
    pub async fn catch(&self, text: &str) -> Option<(String, bool)> {
        let mode = self.settings().catch;
        if self.hosted().is_some() || mode == Catch::Off {
            return None;
        }
        let url = wanted(text)?;
        self.take_link(&url, mode == Catch::Get, false).await
    }

    /// Looks a link up and puts it on the shelf or into the queue.
    pub async fn take_link(&self, url: &Url, download: bool, lists: bool) -> Option<(String, bool)> {
        let link = url.to_string();
        // Copied twice, or already dealt with.
        if read(&self.0.caught).iter().any(|c| c.url == link) || read(&self.0.jobs).values().any(|j| j.url == link) {
            return None;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let host = url.host_str().unwrap_or("Web").trim_start_matches("www.").to_string();
        {
            let mut all = write(&self.0.caught);
            all.insert(
                0,
                Caught {
                    id: id.clone(),
                    url: link.clone(),
                    title: None,
                    site: host,
                    thumbnail: None,
                    duration: None,
                    count: None,
                    kind: CaughtKind::Looking,
                    error: None,
                },
            );
            all.truncate(MAX_CAUGHT);
        }
        self.announce_caught();
        match self.resolve(&link, false, None).await {
            Ok(found) => {
                let (title, kind, count) = match &found {
                    Resolved::Media(m) => (m.title.clone(), CaughtKind::Media, None),
                    Resolved::File(f) => (f.name.clone(), CaughtKind::File, None),
                    Resolved::Collection(c) => (c.title.clone(), CaughtKind::List, Some(c.entries.len())),
                };
                self.change_caught(&id, |c| {
                    (c.title, c.kind, c.count) = (Some(title.clone()), kind, count);
                    if let Resolved::Media(m) = &found {
                        (c.site, c.thumbnail, c.duration) = (m.site.clone(), m.thumbnail.clone(), m.duration);
                    }
                });
                // Thousands of videos must not start because someone copied a channel.
                let start = download && (kind != CaughtKind::List || lists);
                if start && let Err(e) = self.download_caught(std::slice::from_ref(&id)).await {
                    let message = self.public_message(&e);
                    self.change_caught(&id, |c| (c.kind, c.error) = (CaughtKind::Failed, Some(message)));
                    return None;
                }
                Some((title, start))
            }
            Err(e) => {
                let message = self.public_message(&e);
                self.change_caught(&id, |c| (c.kind, c.error) = (CaughtKind::Failed, Some(message)));
                None
            }
        }
    }

    /// Queues caught links with the usual settings.
    pub async fn download_caught(&self, ids: &[String]) -> Result<usize> {
        let picked: Vec<Caught> = read(&self.0.caught).iter().filter(|c| ids.contains(&c.id)).cloned().collect();
        let defaults = self.settings().defaults;
        let mut jobs = Vec::new();
        for c in &picked {
            let job = |output: Option<Output>| NewJob {
                site: Some(c.site.clone()),
                thumbnail: c.thumbnail.clone(),
                ..NewJob::link(&c.url, c.title.clone(), Options { output: output.unwrap_or_else(|| defaults.output.clone()), ..defaults.clone() })
            };
            match c.kind {
                CaughtKind::Media => jobs.push(job(None)),
                CaughtKind::File => jobs.push(job(Some(Output::File))),
                CaughtKind::List => {
                    let Resolved::Collection(list) = self.resolve(&c.url, false, None).await? else { continue };
                    let numbered = self.settings().number_playlists;
                    jobs.extend(list.entries.iter().enumerate().map(|(i, e)| {
                        let output = if e.kind.is_file() { Output::File } else { defaults.output.clone() };
                        let index = numbered.then(|| u32::try_from(i + 1).unwrap_or(1));
                        let options = Options { output, group: Some(list.title.clone()), index, item: e.item, ..defaults.clone() };
                        NewJob {
                            site: Some(list.site.clone()),
                            thumbnail: e.thumbnail.clone(),
                            ..NewJob::link(&e.url, Some(e.title.clone()), options)
                        }
                    }));
                }
                CaughtKind::Looking | CaughtKind::Failed => {}
            }
        }
        let n = jobs.len();
        if n == 0 {
            return Err(Error::invalid("There is nothing to download yet"));
        }
        let mut rest = jobs;
        while !rest.is_empty() {
            let next = rest.split_off(rest.len().min(500));
            self.add(LOCAL_OWNER, rest)?;
            rest = next;
        }
        self.drop_caught(ids);
        Ok(n)
    }

    pub fn drop_caught(&self, ids: &[String]) {
        write(&self.0.caught).retain(|c| !ids.contains(&c.id));
        self.announce_caught();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_meant_for_this_app() {
        for s in [
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            " https://youtu.be/jNQXAC9IVRw\n",
            "https://m.tiktok.com/@a/video/123",
            "https://vimeo.com/1235251718",
            "https://example.com/talk.mp4?x=1",
            "http://files.example.org/a/b.ZIP",
        ] {
            assert!(wanted(s).is_some(), "{s}");
        }
        for s in [
            "hello",
            "https://example.com/page",
            "https://youtube.com/",
            "https://x.com/account/reset?token=abc",
            "https://example.com/a.mp4?token=abc",
            "https://user:pw@example.com/a.mp4",
            "see https://youtu.be/jNQXAC9IVRw",
            "file:///tmp/a.mp4",
            "https://notyoutube.com/watch?v=1",
            "https://accounts.example.com/login/a.mp4",
        ] {
            assert!(wanted(s).is_none(), "{s}");
        }
    }
}
