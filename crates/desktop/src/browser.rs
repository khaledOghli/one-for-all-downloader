//! A plain browser window for sites that need a sign-in. Pages in it have no
//! access to the app: the only thing they can do is say "download this page",
//! and then the person decides in the main window.

use crate::{App, CommandError, Reply, explain};
use ofa_core::model::Cookie;
use ofa_core::{Error, ErrorCode, Service};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use url::Host;

const LABEL: &str = "browser";
/// Never loaded: the click on our button is caught as a navigation to it.
const SIGNAL: &str = "ofa-download";

/// Adds the Download button to every page. A closed shadow root keeps the page's
/// styles out of it and ours out of the page.
const WATCH: &str = include_str!("watch.js");

/// What a page says it played. It is the page's word, so it is only ever shown
/// to the person, who decides.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Report {
    title: String,
    media: Vec<Played>,
    locked: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Played {
    url: String,
    /// The page or frame the player is in; servers often insist on it.
    from: String,
}

#[derive(Debug, Clone, Serialize)]
struct Browsed {
    url: String,
    title: String,
    media: Vec<Played>,
    locked: bool,
}

fn read_report(to: &Url, page: &Url) -> Browsed {
    let text = percent_decode(to.path());
    screened(serde_json::from_str(&text).unwrap_or_default(), page)
}

fn screened(r: Report, page: &Url) -> Browsed {
    let web = |u: &str| Url::parse(u).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
    // A public page has no business pointing at machines in this network.
    let home = is_private(page);
    let mut seen = std::collections::HashSet::new();
    let media = r
        .media
        .into_iter()
        .filter(|m| web(&m.url).is_some_and(|u| home || !is_private(&u)) && web(&m.from).is_some())
        .filter(|m| seen.insert(m.url.clone()))
        .take(12)
        .collect();
    Browsed { url: page.to_string(), title: r.title.chars().take(160).collect(), media, locked: r.locked }
}

/// What the browser extension found a page playing. The same rules as for our window.
pub fn from_extension(page: &Url, title: &str, media: &[String]) -> Option<serde_json::Value> {
    let report =
        Report { title: title.to_string(), media: media.iter().map(|u| Played { url: u.clone(), from: page.to_string() }).collect(), locked: false };
    let b = screened(report, page);
    if b.media.is_empty() { None } else { serde_json::to_value(b).ok() }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |n: usize| b.get(n).and_then(|c| char::from(*c).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push(u8::try_from(h * 16 + l).unwrap_or(b'?'));
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn is_private(u: &Url) -> bool {
    match u.host() {
        Some(Host::Domain(d)) => d == "localhost" || [".localhost", ".local", ".internal"].iter().any(|s| d.ends_with(s)),
        Some(Host::Ipv4(a)) => a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified(),
        Some(Host::Ipv6(a)) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local() || a.to_ipv4_mapped().is_some(),
        None => true,
    }
}

fn failed(e: &tauri::Error) -> CommandError {
    CommandError { code: ErrorCode::Unknown, message: format!("The browser window could not be opened: {e}") }
}

/// Hands the sign-ins to the downloader. Session cookies count too.
fn keep_cookies(w: &WebviewWindow, s: &Service) {
    match w.cookies() {
        Ok(found) => {
            let cookies: Vec<Cookie> = found
                .iter()
                .map(|c| Cookie {
                    domain: c.domain().unwrap_or_default().to_string(),
                    path: c.path().unwrap_or("/").to_string(),
                    secure: c.secure().unwrap_or(false),
                    expires: c.expires_datetime().map(|t| t.unix_timestamp()),
                    name: c.name().to_string(),
                    value: c.value().to_string(),
                })
                .collect();
            // Nothing found is no reason to forget earlier sign-ins.
            if !cookies.is_empty()
                && let Err(e) = s.save_cookies(&cookies)
            {
                tracing::warn!("sign-ins were not kept: {e}");
            }
        }
        Err(e) => tracing::warn!("cookies could not be read: {e}"),
    }
}

#[tauri::command]
pub async fn browse(app: AppHandle, url: String) -> Reply<()> {
    let url = ofa_core::service::parse_link(&url)
        .ok_or_else(|| CommandError { code: ErrorCode::Unknown, message: Error::invalid("Type the address of a site").to_string() })?;
    if let Some(w) = app.get_webview_window(LABEL) {
        w.navigate(url).map_err(|e| failed(&e))?;
        return w.set_focus().map_err(|e| failed(&e));
    }
    let handle = app.clone();
    let w = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url))
        .title("Browser")
        .inner_size(1180.0, 820.0)
        .initialization_script_for_all_frames(WATCH)
        .on_navigation(move |to| {
            if to.scheme() != SIGNAL {
                return matches!(to.scheme(), "http" | "https" | "about" | "blob" | "data");
            }
            let (app, to) = (handle.clone(), to.clone());
            // Reading cookies waits for the window, which is busy with this very callback.
            tauri::async_runtime::spawn(async move {
                let (Some(w), Some(s)) = (app.get_webview_window(LABEL), app.try_state::<Service>()) else { return };
                keep_cookies(&w, &s);
                if let Ok(here) = w.url() {
                    let _ = app.emit_to("main", "ofa-browse", read_report(&to, &here));
                }
                if let Some(main) = app.get_webview_window("main") {
                    let _ = main.unminimize();
                    let _ = main.set_focus();
                }
            });
            false
        })
        // Nobody should type a password without seeing whose page it is.
        .on_page_load(|w, page| {
            let (url, host) = (page.url(), page.url().host_str().unwrap_or("Browser"));
            let _ = w.set_title(&if url.scheme() == "https" { host.to_string() } else { format!("{host} (not secure)") });
        })
        // Sign-in buttons of other services open a small window.
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Allow)
        .build()
        .map_err(|e| failed(&e))?;
    let handle = app.clone();
    let closing = std::sync::atomic::AtomicBool::new(false);
    w.on_window_event(move |e| {
        // Closing after signing in is as good as pressing the button.
        if let WindowEvent::CloseRequested { api, .. } = e
            && !closing.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            api.prevent_close();
            let app = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let (Some(w), Some(s)) = (app.get_webview_window(LABEL), app.try_state::<Service>()) {
                    keep_cookies(&w, &s);
                    let _ = w.destroy();
                }
            });
        }
    });
    Ok(())
}

#[tauri::command]
pub fn signed_in(s: App<'_>) -> bool {
    s.signed_in()
}

/// Signs out everywhere: in the window and for downloads.
#[tauri::command]
pub async fn forget_sign_ins(app: AppHandle, s: App<'_>) -> Reply<()> {
    s.save_cookies(&[]).map_err(explain(&s))?;
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.clear_all_browsing_data();
        let _ = w.destroy();
    } else if let Some(w) = app.get_webview_window("main") {
        // Both windows share one store, and the interface keeps nothing in it.
        let _ = w.clear_all_browsing_data();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(page: &str, json: &str) -> Browsed {
        let mut to = String::from("ofa-download:");
        json.bytes().for_each(|b| to.push_str(&format!("%{b:02X}")));
        read_report(&Url::parse(&to).unwrap(), &Url::parse(page).unwrap())
    }

    #[test]
    fn reads_what_a_page_played() {
        let r = report(
            "https://a.com/x",
            r#"{"title":"Clip é","media":[{"url":"https://cdn.com/v.m3u8?t=1%20","sure":3,"from":"https://a.com/x"},{"url":"https://cdn.com/v.m3u8?t=1%20","sure":1,"from":"https://a.com/x"}]}"#,
        );
        assert_eq!((r.title.as_str(), r.media.len(), r.media[0].url.as_str()), ("Clip é", 1, "https://cdn.com/v.m3u8?t=1%20"));
    }

    #[test]
    fn a_page_cannot_point_at_this_network() {
        for bad in [
            "http://127.0.0.1:22/",
            "http://localhost/x.mp4",
            "http://192.168.1.1/x.mp4",
            "http://[::1]/a.mp4",
            "file:///etc/passwd",
            "http://nas.local/v.mp4",
        ] {
            let r = report("https://a.com/", &format!(r#"{{"media":[{{"url":"{bad}","from":"https://a.com/"}}]}}"#));
            assert!(r.media.is_empty(), "{bad}");
        }
        assert!(report("https://a.com/", "not json").media.is_empty());
    }
}
