#![cfg_attr(test, allow(clippy::unwrap_used))]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop app: the same core as the web server, reached through Tauri commands.

mod background;
mod browser;

use ofa_core::convert::Media;
use ofa_core::model::{BROWSERS, Caught, Event, Follow, Job, Move, NewFollow, NewJob, Resolved, Settings};
use ofa_core::service::LOCAL_OWNER;
use ofa_core::tools::{Tool, ToolStatus};
use ofa_core::{Error, ErrorCode, Service, paths};
use ofa_server::phone;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager, RunEvent, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::broadcast::error::RecvError;

#[derive(Debug, Serialize)]
struct CommandError {
    code: ErrorCode,
    message: String,
}

type Reply<T> = Result<T, CommandError>;

/// Phrases the error for people, the same way the web server does.
fn explain(s: &Service) -> impl FnOnce(Error) -> CommandError + '_ {
    |e| CommandError { code: e.code(), message: s.public_message(&e) }
}

/// Whether the interface has asked for anything yet.
#[derive(Default)]
struct Shown(AtomicBool);

type App<'a> = State<'a, Service>;

#[tauri::command]
async fn info(s: App<'_>, shown: State<'_, Shown>) -> Reply<serde_json::Value> {
    if !shown.0.swap(true, Ordering::Relaxed) {
        tracing::info!("interface loaded");
    }
    Ok(serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "hosted": null, "browsers": BROWSERS, "desktop": true, "gpu": s.gpu().await }))
}

/// A newer version on the website, looked for when the window opens and then once a day.
#[tauri::command]
async fn newer() -> Option<ofa_core::latest::Latest> {
    ofa_core::latest::newer_than(env!("CARGO_PKG_VERSION")).await
}

/// Opens the website's download page in the browser; nothing else may be opened this way.
#[tauri::command]
fn open_site(app: tauri::AppHandle, url: String) -> Reply<()> {
    if !url.starts_with("https://one-for-all-app.vercel.app/") {
        return Err(CommandError { code: ErrorCode::Unknown, message: "Only the One for All website opens here.".into() });
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| CommandError { code: ErrorCode::Unknown, message: format!("The browser could not be opened: {e}") })
}

#[tauri::command]
async fn resolve(s: App<'_>, input: String, whole_page: bool, search_on: Option<String>) -> Reply<Resolved> {
    s.resolve(&input, whole_page, search_on.as_deref()).await.map_err(explain(&s))
}

#[tauri::command]
fn jobs(s: App<'_>) -> Vec<Job> {
    s.jobs(LOCAL_OWNER)
}

#[tauri::command]
fn add(s: App<'_>, jobs: Vec<NewJob>) -> Reply<Vec<Job>> {
    s.add(LOCAL_OWNER, jobs).map_err(explain(&s))
}

#[tauri::command]
fn pause(s: App<'_>, id: String) -> Reply<()> {
    s.pause(LOCAL_OWNER, &id).map_err(explain(&s))
}

#[tauri::command]
fn stop(s: App<'_>, id: String) -> Reply<()> {
    s.stop_and_save(LOCAL_OWNER, &id).map_err(explain(&s))
}

#[tauri::command]
fn resume(s: App<'_>, id: String) -> Reply<()> {
    s.resume(LOCAL_OWNER, &id).map_err(explain(&s))
}

#[tauri::command]
fn keep_anyway(s: App<'_>, id: String) -> Reply<()> {
    s.keep_anyway(LOCAL_OWNER, &id).map_err(explain(&s))
}

#[tauri::command]
async fn remove(s: App<'_>, id: String, files: bool) -> Reply<()> {
    s.remove(LOCAL_OWNER, &id, files).await.map_err(explain(&s))
}

#[tauri::command]
fn settings(s: App<'_>) -> Settings {
    s.settings()
}

#[tauri::command]
fn default_settings() -> Settings {
    Settings::default()
}

#[tauri::command]
fn save_settings(app: tauri::AppHandle, s: App<'_>, settings: Settings) -> Reply<Settings> {
    let saved = s.set_settings(settings).map_err(explain(&s))?;
    background::apply(&app, &saved);
    Ok(saved)
}

#[tauri::command]
fn reorder(s: App<'_>, id: String, to: Move) -> Reply<()> {
    s.reorder(LOCAL_OWNER, &id, to).map_err(explain(&s))
}

#[tauri::command]
fn reschedule(s: App<'_>, id: String, start_at: i64) -> Reply<()> {
    s.reschedule(LOCAL_OWNER, &id, start_at).map_err(explain(&s))
}

#[tauri::command]
fn caught(s: App<'_>) -> Vec<Caught> {
    s.caught()
}

#[tauri::command]
async fn download_caught(s: App<'_>, ids: Vec<String>) -> Reply<usize> {
    s.download_caught(&ids).await.map_err(explain(&s))
}

#[tauri::command]
fn drop_caught(s: App<'_>, ids: Vec<String>) {
    s.drop_caught(&ids);
}

#[tauri::command]
fn follows(s: App<'_>) -> Vec<Follow> {
    s.follows()
}

#[tauri::command]
async fn follow(s: App<'_>, follow: NewFollow) -> Reply<Vec<Follow>> {
    s.follow(follow).await.map_err(explain(&s))
}

#[tauri::command]
fn unfollow(s: App<'_>, id: String) -> Reply<Vec<Follow>> {
    s.unfollow(&id).map_err(explain(&s))
}

#[tauri::command]
async fn check_follow(s: App<'_>, id: String) -> Reply<usize> {
    s.check_follow(&id).await.map_err(explain(&s))
}

#[tauri::command]
fn pause_follow(s: App<'_>, id: String, paused: bool) -> Reply<Vec<Follow>> {
    s.pause_follow(&id, paused).map_err(explain(&s))
}

/// The way in for phones, while it is open.
struct Phones {
    key: phone::Key,
    door: tokio::sync::Mutex<Option<phone::Door>>,
}

#[tauri::command]
async fn phones(p: State<'_, Phones>) -> Reply<Option<phone::Invitation>> {
    Ok(p.door.lock().await.as_ref().and_then(|d| phone::invite(&p.key, d.port)))
}

#[tauri::command]
async fn set_phones(s: App<'_>, p: State<'_, Phones>, on: bool) -> Reply<Option<phone::Invitation>> {
    let mut door = p.door.lock().await;
    if on && door.is_none() {
        *door = Some(phone::open((*s).clone(), p.key.clone(), phone::PORT).await.map_err(explain(&s))?);
    } else if !on {
        *door = None;
    }
    s.set_settings(Settings { phone: on, ..s.settings() }).map_err(explain(&s))?;
    Ok(door.as_ref().and_then(|d| phone::invite(&p.key, d.port)))
}

/// Turns every phone away that was let in before.
#[tauri::command]
async fn forget_phones(s: App<'_>, p: State<'_, Phones>) -> Reply<Option<phone::Invitation>> {
    p.key.renew(s.data_dir()).map_err(explain(&s))?;
    Ok(p.door.lock().await.as_ref().and_then(|d| phone::invite(&p.key, d.port)))
}

#[tauri::command]
async fn tools(s: App<'_>) -> Reply<Vec<ToolStatus>> {
    Ok(s.tools().await)
}

#[tauri::command]
async fn install(s: App<'_>, tool: Tool) -> Reply<Vec<ToolStatus>> {
    s.install_tool(tool).await.map_err(explain(&s))
}

#[tauri::command]
async fn inspect(app: tauri::AppHandle, s: App<'_>, path: PathBuf) -> Reply<Media> {
    let media = s.inspect(&path).await.map_err(explain(&s))?;
    // Only files the person picked can be played in the window.
    let _ = app.asset_protocol_scope().allow_file(&path);
    Ok(media)
}

/// The links in a text file, for adding many at once.
#[tauri::command]
async fn read_links(path: PathBuf) -> Reply<String> {
    let bad = |m: &str| CommandError { code: ErrorCode::Unknown, message: m.into() };
    if !path.extension().is_some_and(|e| ["txt", "csv", "md", "urls"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
        return Err(bad("Choose a text file with one link per line"));
    }
    if tokio::fs::metadata(&path).await.is_ok_and(|m| m.len() > 4 << 20) {
        return Err(bad("That file is too large to be a list of links"));
    }
    tokio::fs::read(&path).await.map(|b| String::from_utf8_lossy(&b).into_owned()).map_err(|_| bad("The file could not be read"))
}

fn path_of(s: &Service, id: &str, index: usize) -> Reply<PathBuf> {
    let file = s.file(LOCAL_OWNER, id, index).map_err(explain(s))?;
    file.path.filter(|p| p.exists()).ok_or_else(|| CommandError { code: ErrorCode::NotFound, message: "That file was moved or deleted".into() })
}

/// Types that run code when opened. They are shown in their folder instead.
const RUNNABLE: &[&str] = &[
    "app", "apk", "appimage", "bat", "cmd", "com", "command", "cpl", "deb", "desktop", "dmg", "exe", "hta", "jar", "js", "jse", "lnk", "msi", "msix",
    "pkg", "ps1", "py", "reg", "rpm", "run", "scr", "sh", "terminal", "tool", "vb", "vbe", "vbs", "workflow", "wsf", "html", "htm", "svg", "webloc",
    "url",
];

#[tauri::command]
fn open_file(app: tauri::AppHandle, s: App<'_>, id: String, index: usize) -> Reply<()> {
    let path = path_of(&s, &id, index)?;
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let result = if ext.is_empty() || RUNNABLE.contains(&ext.as_str()) {
        app.opener().reveal_item_in_dir(&path)
    } else {
        app.opener().open_path(path.to_string_lossy(), None::<&str>)
    };
    result.map_err(|e| CommandError { code: ErrorCode::Unknown, message: format!("The file could not be opened: {e}") })
}

#[tauri::command]
fn reveal_file(app: tauri::AppHandle, s: App<'_>, id: String, index: usize) -> Reply<()> {
    let path = path_of(&s, &id, index)?;
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| CommandError { code: ErrorCode::Unknown, message: format!("The folder could not be opened: {e}") })
}

/// Passes events to the window and keeps the computer awake while work is going on.
async fn forward(app: tauri::AppHandle, service: Service) {
    let mut events = service.subscribe();
    let mut awake = None;
    loop {
        match events.recv().await {
            Ok(e) => {
                let changes_activity = matches!(&e, Event::Job { .. } | Event::Removed { .. });
                if let Err(err) = app.emit("ofa", &e) {
                    tracing::warn!("event not delivered: {err}");
                }
                if changes_activity {
                    background::after_all(&app, &service);
                    let busy = service.busy() && service.settings().keep_awake;
                    if busy && awake.is_none() {
                        awake = keepawake::Builder::default().idle(true).reason("Downloading").app_name("One for All").create().ok();
                    } else if !busy {
                        awake = None;
                    }
                }
            }
            Err(RecvError::Lagged(_)) => {
                let _ = app.emit("ofa", serde_json::json!({ "type": "resync" }));
            }
            Err(RecvError::Closed) => return,
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,ofa_core=info,ofa_desktop=info".into()))
        .init();
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            background::show(app);
            // Windows and Linux hand links over as arguments.
            for a in args.iter().skip(1) {
                background::open_link(app, a);
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_autostart::Builder::new().arg("--hidden").build())
        .plugin(background::hotkeys())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        // Shown once the page is drawn: no white flash while it loads.
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished && !std::env::args().any(|a| a == "--hidden") {
                let _ = webview.window().show();
            }
        })
        .setup(|app| match tauri::async_runtime::block_on(Service::open(paths::data_dir(), None)) {
            Ok(service) => {
                tauri::async_runtime::block_on(service.look_after_tools());
                let key = phone::Key::load(service.data_dir())?;
                let door = if service.settings().phone {
                    tauri::async_runtime::block_on(phone::open(service.clone(), key.clone(), phone::PORT))
                        .inspect_err(|e| tracing::warn!("phones cannot connect: {e}"))
                        .ok()
                } else {
                    None
                };
                app.manage(Phones { key, door: tokio::sync::Mutex::new(door) });
                app.manage(Shown::default());
                app.manage(service.clone());
                app.manage(background::State::default());
                background::start(app.handle(), &service)?;
                tauri::async_runtime::spawn(forward(app.handle().clone(), service));
                Ok(())
            }
            Err(e) => {
                app.dialog().message(e.to_string()).kind(MessageDialogKind::Error).title("One for All could not start").blocking_show();
                Err(e.into())
            }
        })
        .invoke_handler(tauri::generate_handler![
            info,
            newer,
            open_site,
            resolve,
            jobs,
            add,
            pause,
            resume,
            keep_anyway,
            stop,
            remove,
            settings,
            default_settings,
            save_settings,
            follows,
            follow,
            unfollow,
            check_follow,
            pause_follow,
            phones,
            set_phones,
            forget_phones,
            tools,
            install,
            inspect,
            read_links,
            reorder,
            reschedule,
            caught,
            download_caught,
            drop_caught,
            background::when_done,
            background::set_when_done,
            background::starts_with_computer,
            background::set_starts_with_computer,
            background::waiting_link,
            browser::browse,
            browser::signed_in,
            browser::forget_sign_ins,
            open_file,
            reveal_file
        ])
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|handle, event| {
            background::on_event(handle, &event);
            // Parts are kept, so whatever was running continues next time.
            if let RunEvent::Exit = event
                && let Some(s) = handle.try_state::<Service>()
            {
                tauri::async_runtime::block_on(s.shutdown());
            }
        }),
        Err(e) => {
            tracing::error!("could not start: {e}");
            std::process::exit(1);
        }
    }
}
