//! What works while the window is closed: the menu bar, the key combination,
//! copied links, links handed over by browsers, and what happens after the last
//! download.

use crate::{App, CommandError, Reply};
use ofa_core::model::{Catch, JobState, Settings};
use ofa_core::service::{LOCAL_OWNER, parse_link};
use ofa_core::{ErrorCode, Service, catch};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Url, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_global_shortcut::{Builder, Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;

/// How long the person has to say no.
const GRACE: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhenDone {
    #[default]
    Nothing,
    Quit,
    Sleep,
    ShutDown,
}

#[derive(Default)]
pub struct State {
    when_done: Mutex<WhenDone>,
    /// Something was running since the choice was made.
    worked: AtomicBool,
    counting: AtomicBool,
    quitting: AtomicBool,
    /// A link that arrived before the window was ready.
    link: Mutex<Option<Handed>>,
    catching: Mutex<Option<CheckMenuItem<Wry>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Handed {
    url: String,
    /// Look it up at once, or only fill it in.
    look: bool,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn show(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.show();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn say(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Quit for real, instead of going to the menu bar.
fn quit(app: &AppHandle) {
    app.state::<State>().quitting.store(true, Ordering::Relaxed);
    app.exit(0);
}

// ---- setting up ---------------------------------------------------------------

fn shortcut() -> Shortcut {
    let main = if cfg!(target_os = "macos") { Modifiers::SUPER } else { Modifiers::CONTROL };
    Shortcut::new(Some(main | Modifiers::ALT | Modifiers::SHIFT), Code::KeyD)
}

pub fn hotkeys() -> tauri::plugin::TauriPlugin<Wry> {
    Builder::new()
        .with_handler(|app, _, event| {
            if event.state == ShortcutState::Pressed {
                download_copied(app);
            }
        })
        .build()
}

pub fn start(app: &AppHandle, service: &Service) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let settings = service.settings();
    let catching = CheckMenuItem::with_id(app, "catch", "Collect copied links", true, settings.catch != Catch::Off, None::<&str>)?;
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &item("copied", "Download copied link")?,
            &catching,
            &line()?,
            &item("pause", "Pause all")?,
            &item("resume", "Continue all")?,
            &line()?,
            &item("show", "Open One for All")?,
            &item("quit", "Quit")?,
        ],
    )?;
    *locked(&app.state::<State>().catching) = Some(catching);
    let mut tray = TrayIconBuilder::with_id("main").menu(&menu).tooltip("One for All").on_menu_event(|app, e| chosen(app, e.id.as_ref()));
    if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png")) {
        tray = tray.icon_templated(icon);
    }
    tray.build(app)?;
    apply(app, &settings);
    // A development copy is not registered; a missing link handler is no reason to stop.
    #[cfg(any(windows, target_os = "linux"))]
    let _ = app.deep_link().register_all();
    let handle = app.clone();
    app.deep_link().on_open_url(move |e| {
        for u in e.urls() {
            open_link(&handle, u.as_str());
        }
    });
    if std::env::args().any(|a| a == "--hidden")
        && let Some(w) = app.get_webview_window("main")
    {
        let _ = w.hide();
    } else if let Some(w) = app.get_webview_window("main") {
        // Should the page never say it is ready, the window still comes.
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let _ = w.show();
        });
    }
    tauri::async_runtime::spawn(watch_copies(app.clone(), service.clone()));
    Ok(())
}

/// Follows the settings.
pub fn apply(app: &AppHandle, s: &Settings) {
    let keys = app.global_shortcut();
    let on = keys.is_registered(shortcut());
    if s.hotkey && !on {
        match keys.register(shortcut()) {
            Ok(()) => tracing::info!("the key combination is ready"),
            Err(e) => tracing::info!("the key combination is taken: {e}"),
        }
    } else if !s.hotkey && on {
        let _ = keys.unregister(shortcut());
    }
    if let Some(c) = locked(&app.state::<State>().catching).as_ref() {
        let _ = c.set_checked(s.catch != Catch::Off);
    }
}

fn chosen(app: &AppHandle, id: &str) {
    let service = app.state::<Service>().inner().clone();
    match id {
        "copied" => download_copied(app),
        "catch" => {
            let s = service.settings();
            let catch = if s.catch == Catch::Off { Catch::Ask } else { Catch::Off };
            if let Ok(s) = service.set_settings(Settings { catch, ..s }) {
                apply(app, &s);
                let _ = app.emit("ofa-settings", ());
            }
        }
        "pause" => {
            for j in service.jobs(LOCAL_OWNER).iter().filter(|j| j.state.is_active() || j.state == JobState::Queued) {
                let _ = service.pause(LOCAL_OWNER, &j.id);
            }
        }
        "resume" => {
            for j in service.jobs(LOCAL_OWNER).iter().filter(|j| j.state == JobState::Paused) {
                let _ = service.resume(LOCAL_OWNER, &j.id);
            }
        }
        "quit" => quit(app),
        _ => show(app),
    }
}

pub fn on_event(app: &AppHandle, event: &RunEvent) {
    match event {
        RunEvent::WindowEvent { label, event: WindowEvent::CloseRequested { api, .. }, .. } if label == "main" => {
            let state = app.state::<State>();
            let service = app.state::<Service>();
            if service.settings().background && !state.quitting.load(Ordering::Relaxed) {
                api.prevent_close();
                #[cfg(target_os = "macos")]
                let _ = app.hide();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { has_visible_windows: false, .. } => show(app),
        _ => {}
    }
}

// ---- copied links ---------------------------------------------------------------

fn download_copied(app: &AppHandle) {
    let Some(text) = app.clipboard().read_text().ok().filter(|t| t.len() <= 4096) else {
        return say(app, "Nothing copied", "Copy a link first, then try again.");
    };
    let Some(url) = parse_link(&text).filter(|u| !u.host_str().unwrap_or_default().is_empty()) else {
        return say(app, "That is not a link", "Copy a link first, then try again.");
    };
    let (app, service) = (app.clone(), app.state::<Service>().inner().clone());
    tauri::async_runtime::spawn(async move {
        match service.take_link(&url, true, false).await {
            Some((title, true)) => say(&app, "Downloading", &title),
            Some((title, false)) => {
                say(&app, "That is a list", &format!("{title}. Open One for All to choose."));
            }
            None if service.jobs(LOCAL_OWNER).iter().any(|j| j.url == url.as_str()) => say(&app, "Already there", "That link is in the list."),
            None => say(&app, "Could not be downloaded", "Open One for All to see why."),
        }
    });
}

/// Counts up whenever something is copied, without looking at what it is.
#[cfg(target_os = "macos")]
fn copies() -> Option<(isize, bool)> {
    use objc2_app_kit::NSPasteboard;
    let board = NSPasteboard::generalPasteboard();
    // Password managers mark what nobody should read.
    let secret = board.types().is_some_and(|t| {
        t.iter().any(|t| {
            matches!(t.to_string().as_str(), "org.nspasteboard.ConcealedType" | "org.nspasteboard.TransientType" | "com.agilebits.onepassword")
        })
    });
    Some((board.changeCount(), secret))
}

#[cfg(not(target_os = "macos"))]
fn copies() -> Option<(isize, bool)> {
    None
}

async fn watch_copies(app: AppHandle, service: Service) {
    let mut count = None;
    let mut last = String::new();
    let mut was_on = false;
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let on = service.settings().catch != Catch::Off;
        let seen = copies();
        // What was copied before it was switched on is nobody's business.
        if !on || !was_on {
            if on && seen.is_none() {
                last = app.clipboard().read_text().unwrap_or_default();
            }
            (count, was_on) = (seen.map(|s| s.0), on);
            continue;
        }
        if let Some((n, secret)) = seen
            && (count.replace(n) == Some(n) || secret)
        {
            continue;
        }
        let Ok(text) = app.clipboard().read_text() else { continue };
        if text.len() > 4096 || text == last && seen.is_none() {
            continue;
        }
        last.clone_from(&text);
        if catch::wanted(&text).is_none() {
            continue;
        }
        let (app, service) = (app.clone(), service.clone());
        tauri::async_runtime::spawn(async move {
            match service.catch(&text).await {
                Some((title, true)) => say(&app, "Downloading", &title),
                Some((title, false)) => say(&app, "Link collected", &title),
                None => {}
            }
        });
    }
}

// ---- links from browsers ----------------------------------------------------------

/// `oneforall://get?url=…`. Any website can open such an address, so nothing is
/// ever downloaded because of one: it is shown, and the person decides. Links into
/// this network are only filled in.
pub fn open_link(app: &AppHandle, text: &str) {
    let Some(handed) = read_link(text) else { return };
    tracing::info!(look = handed.look, "a link was handed over");
    show(app);
    if let Some(played) = read_media(text).filter(|_| handed.look) {
        let _ = app.emit("ofa-browse", played);
        return;
    }
    *locked(&app.state::<State>().link) = Some(handed.clone());
    let _ = app.emit("ofa-link", handed);
}

fn read_link(text: &str) -> Option<Handed> {
    let link = Url::parse(text).ok().filter(|u| u.scheme() == "oneforall" && text.len() < 8192)?;
    let url = link.query_pairs().find(|(k, _)| k == "url").and_then(|(_, v)| Url::parse(&v).ok())?;
    matches!(url.scheme(), "http" | "https").then(|| Handed { look: !crate::browser::is_private(&url), url: url.to_string() })
}

fn read_media(text: &str) -> Option<serde_json::Value> {
    let link = Url::parse(text).ok()?;
    let all = |key: &str| link.query_pairs().filter(|(k, _)| k == key).map(|(_, v)| v.into_owned()).take(12).collect::<Vec<_>>();
    let page = Url::parse(all("url").first()?).ok()?;
    crate::browser::from_extension(&page, all("title").first().map_or("", String::as_str), &all("media"))
}

/// The window asks once it is ready; a link may have opened the app.
#[tauri::command]
pub fn waiting_link(state: tauri::State<'_, State>) -> Option<Handed> {
    locked(&state.link).take()
}

// ---- starting with the computer -----------------------------------------------------

#[tauri::command]
pub fn starts_with_computer(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_starts_with_computer(app: AppHandle, on: bool) -> Reply<bool> {
    let a = app.autolaunch();
    let done = if on { a.enable() } else { a.disable() };
    done.map_err(|e| CommandError { code: ErrorCode::Unknown, message: format!("That could not be changed: {e}") })?;
    Ok(a.is_enabled().unwrap_or(on))
}

// ---- after the last download ----------------------------------------------------------

#[tauri::command]
pub fn when_done(state: tauri::State<'_, State>) -> WhenDone {
    *locked(&state.when_done)
}

#[tauri::command]
pub fn set_when_done(app: AppHandle, s: App<'_>, what: WhenDone) -> WhenDone {
    let state = app.state::<State>();
    *locked(&state.when_done) = what;
    state.worked.store(s.busy(), Ordering::Relaxed);
    what
}

/// Nothing is running and nothing is waiting to.
fn finished(s: &Service) -> bool {
    !s.busy() && !s.jobs(LOCAL_OWNER).iter().any(|j| matches!(j.state, JobState::Queued | JobState::Scheduled) || j.state.is_active())
}

pub fn after_all(app: &AppHandle, service: &Service) {
    let state = app.state::<State>();
    if *locked(&state.when_done) == WhenDone::Nothing {
        return;
    }
    if service.busy() {
        state.worked.store(true, Ordering::Relaxed);
    }
    if !state.worked.load(Ordering::Relaxed) || state.counting.swap(true, Ordering::Relaxed) {
        return;
    }
    let (app, service) = (app.clone(), service.clone());
    tauri::async_runtime::spawn(async move {
        // The last job gives its place back a moment after it says it is done.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let state = app.state::<State>();
        let still = || finished(&service) && *locked(&state.when_done) != WhenDone::Nothing;
        let mut left = GRACE;
        while still() && left > 0 {
            if left == GRACE {
                show(&app);
                say(&app, "All done", "One for All is about to finish for today. Open it to stop that.");
            }
            let _ = app.emit("ofa-countdown", left);
            tokio::time::sleep(Duration::from_secs(1)).await;
            left -= 1;
        }
        let _ = app.emit("ofa-countdown", 0);
        state.counting.store(false, Ordering::Relaxed);
        if still() && left == 0 {
            let what = std::mem::take(&mut *locked(&state.when_done));
            finish(&app, what);
        }
    });
}

fn command(what: WhenDone) -> Option<(&'static str, &'static [&'static str])> {
    match what {
        WhenDone::Sleep if cfg!(target_os = "macos") => Some(("pmset", &["sleepnow"])),
        WhenDone::Sleep if cfg!(windows) => Some(("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"])),
        WhenDone::Sleep => Some(("systemctl", &["suspend"])),
        // Asks every app to close, so nothing unsaved is lost.
        WhenDone::ShutDown if cfg!(target_os = "macos") => Some(("osascript", &["-e", "tell application \"System Events\" to shut down"])),
        WhenDone::ShutDown if cfg!(windows) => Some(("shutdown", &["/s", "/t", "0"])),
        WhenDone::ShutDown => Some(("systemctl", &["poweroff"])),
        WhenDone::Nothing | WhenDone::Quit => None,
    }
}

fn finish(app: &AppHandle, what: WhenDone) {
    match command(what) {
        Some((program, args)) => {
            if let Err(e) = std::process::Command::new(program).args(args).spawn() {
                say(app, "That did not work", &e.to_string());
            }
        }
        None if what == WhenDone::Quit => quit(app),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_from_browsers_are_only_ever_web_links() {
        let read = |u: &str| read_link(&format!("oneforall://get?url={}", url::form_urlencoded::byte_serialize(u.as_bytes()).collect::<String>()));
        assert!(read("https://youtu.be/abc").unwrap().look);
        assert!(!read("http://192.168.1.1/admin").unwrap().look, "only filled in");
        assert!(!read("http://localhost:4870/api").unwrap().look);
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "oneforall://get?url=x", ""] {
            assert!(read(bad).is_none(), "{bad}");
        }
        assert!(read_link("https://example.com/?url=https://a.com").is_none());
        assert!(read_link("oneforall://get").is_none());
    }

    #[test]
    fn streams_a_page_plays_are_screened() {
        let media = |m: &str| {
            let q: String = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("url", "https://a.com/watch")
                .append_pair("title", "A & B")
                .append_pair("media", m)
                .finish();
            read_media(&format!("oneforall://get?{q}"))
        };
        let v = media("https://cdn.a.com/x.m3u8?k=1").unwrap();
        assert_eq!((v["title"].as_str(), v["media"][0]["from"].as_str()), (Some("A & B"), Some("https://a.com/watch")));
        for bad in ["http://192.168.0.1/x.mp4", "file:///etc/passwd", "http://localhost/x", "x"] {
            assert!(media(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_sleep_and_shut_down_run_something() {
        assert!(command(WhenDone::Nothing).is_none() && command(WhenDone::Quit).is_none());
        assert!(command(WhenDone::Sleep).is_some() && command(WhenDone::ShutDown).is_some());
    }
}
