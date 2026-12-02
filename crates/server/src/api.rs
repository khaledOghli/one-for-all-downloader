//! HTTP API. Thin: every rule about downloads lives in `ofa-core`.

use crate::phone::Key;
use axum::Json;
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Router};
use futures_util::Stream;
use ofa_core::convert::Media;
use ofa_core::folders::{self, Listing};
use ofa_core::model::{BROWSERS, Caught, Event, Follow, Job, Move, NewFollow, NewJob, Resolved, Settings};
use ofa_core::service::{LOCAL_OWNER, parse_link};
use ofa_core::tools::{Tool, ToolStatus};
use ofa_core::{Error, ErrorCode, Service};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, broadcast};
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeFile;

#[derive(Debug, Clone, Default)]
pub struct Config {
    /// Believe X-Forwarded-For, and assume visitors arrive over HTTPS.
    pub trust_proxy: bool,
    /// Answers paired phones instead of this computer.
    pub phone: Option<Key>,
}

struct AppInner {
    service: Service,
    config: Config,
    resolving: Semaphore,
    rates: Mutex<HashMap<IpAddr, (Instant, f64)>>,
}

type App = Arc<AppInner>;

#[derive(Clone)]
struct Owner(String);

pub struct ApiError(Error, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0.code() {
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::Limit => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::Blocked => StatusCode::FORBIDDEN,
            ErrorCode::Invalid => StatusCode::BAD_REQUEST,
            _ if matches!(self.0, Error::Io(_) | Error::Db(_)) => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::UNPROCESSABLE_ENTITY,
        };
        (status, Json(json!({ "code": self.0.code(), "message": self.1 }))).into_response()
    }
}

type Reply<T> = Result<T, ApiError>;

impl AppInner {
    fn err(&self, e: Error) -> ApiError {
        let message = self.service.public_message(&e);
        ApiError(e, message)
    }

    /// One token a second per address, with a burst of twenty.
    fn within_rate(&self, ip: IpAddr) -> bool {
        let mut rates = self.rates.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        if rates.len() > 50_000 {
            rates.retain(|_, (t, _)| now.duration_since(*t) < Duration::from_secs(60));
        }
        let (last, tokens) = rates.entry(ip).or_insert((now, 20.0));
        *tokens = (*tokens + now.duration_since(*last).as_secs_f64()).min(20.0);
        *last = now;
        if *tokens < 1.0 {
            return false;
        }
        *tokens -= 1.0;
        true
    }
}

pub fn router(service: Service, config: Config) -> Router {
    let app = Arc::new(AppInner { service, config, resolving: Semaphore::new(8), rates: Mutex::default() });
    let api = Router::new()
        .route("/app", get(app_info))
        .route("/resolve", post(resolve))
        .route("/jobs", get(jobs).post(add))
        .route("/jobs/{id}", delete(remove))
        .route("/jobs/{id}/pause", post(pause))
        .route("/jobs/{id}/resume", post(resume))
        .route("/jobs/{id}/keep", post(keep_anyway))
        .route("/jobs/{id}/stop", post(stop))
        .route("/jobs/{id}/order", post(reorder))
        .route("/jobs/{id}/when", post(reschedule))
        .route("/caught", get(caught).post(take))
        .route("/caught/download", post(download_caught))
        .route("/caught/drop", post(drop_caught))
        .route("/jobs/{id}/files/{n}", get(file))
        .route("/events", get(events))
        .route("/settings", get(settings).put(set_settings))
        .route("/settings/default", get(default_settings))
        .route("/folders", get(folders).post(new_folder))
        .route("/pair", post(pair))
        .route("/uploads", post(upload).layer(DefaultBodyLimit::disable()))
        .route("/uploads/{id}", get(inspect_upload).delete(drop_upload))
        .route("/follows", get(follows).post(follow))
        .route("/follows/{id}", delete(unfollow))
        .route("/follows/{id}/check", post(check_follow))
        .route("/follows/{id}/pause", post(pause_follow))
        .route("/follows/{id}/continue", post(continue_follow))
        .route("/tools", get(tools))
        .route("/tools/{tool}/install", post(install))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(app.clone(), gate));
    Router::new()
        .nest("/api", api)
        .route("/healthz", get(|| async { "ok" }))
        .fallback(crate::assets::serve)
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(security_headers))
        .with_state(app)
}

const CSP: &str = "default-src 'self'; img-src 'self' https: http: data:; media-src 'self' https: http:; style-src 'self' 'unsafe-inline'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(CSP));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    res
}

/// Decides who is asking, and refuses requests other websites make on their behalf.
async fn gate(State(app): State<App>, mut req: Request, next: Next) -> Response {
    let refuse = |m: &str| (StatusCode::FORBIDDEN, Json(json!({ "code": "blocked", "message": m }))).into_response();
    let h = req.headers();
    let text = |n: header::HeaderName| h.get(n).and_then(|v| v.to_str().ok());
    let host = text(header::HOST).unwrap_or_default().to_string();

    // A page on evil.com that resolves to 127.0.0.1 still says "Host: evil.com".
    match &app.config.phone {
        None if app.service.hosted().is_none() && !is_local_host(&host) => return refuse("Open this app through localhost"),
        Some(_) if !is_private_address(&host) => return refuse("Open this app through the address in the code"),
        _ => {}
    }
    if h.get("sec-fetch-site").is_some_and(|v| v != "same-origin" && v != "none") {
        return refuse("Requests from other websites are not accepted");
    }
    if let Some(origin) = text(header::ORIGIN) {
        let origin_host = origin.parse::<Uri>().ok().and_then(|u| u.authority().map(|a| a.as_str().to_string()));
        if origin_host.as_deref() != Some(host.as_str()) {
            return refuse("Requests from other websites are not accepted");
        }
    }
    // Forms cannot set this header, so old browsers are covered as well.
    let reads = matches!(req.method().as_str(), "GET" | "HEAD");
    if !reads && h.get("x-ofa").is_none() {
        return refuse("The x-ofa header is missing");
    }

    if let Some(key) = &app.config.phone {
        let cookie = text(header::COOKIE).and_then(|c| c.split(';').find_map(|p| p.trim().strip_prefix("ofa_phone=")));
        let known = cookie.is_some_and(|c| key.fits(c));
        if !known && req.uri().path() != "/pair" {
            let m = "Scan the code on your computer first";
            return (StatusCode::UNAUTHORIZED, Json(json!({ "code": "pair", "message": m }))).into_response();
        }
        let path = req.uri().path();
        // A phone can download and convert. What changes this computer stays here.
        let only_here = path.starts_with("/folders") || path.starts_with("/settings") && !reads || path.starts_with("/tools") && !reads;
        if only_here {
            return refuse("Change this on the computer itself");
        }
    }

    let mut set_cookie = None;
    let owner = if app.service.hosted().is_none() {
        LOCAL_OWNER.to_string()
    } else {
        let found = text(header::COOKIE)
            .and_then(|c| c.split(';').find_map(|p| p.trim().strip_prefix("ofa=").map(str::to_string)))
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()));
        let secret = found.unwrap_or_else(|| {
            let s = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
            let secure = if app.config.trust_proxy { "; Secure" } else { "" };
            set_cookie = HeaderValue::from_str(&format!("ofa={s}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000{secure}")).ok();
            s
        });
        // Jobs carry the owner, so it must not be the cookie itself.
        hex::encode(Sha256::digest(secret))
    };
    req.extensions_mut().insert(Owner(owner));
    let mut res = next.run(req).await;
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(c) = set_cookie {
        res.headers_mut().insert(header::SET_COOKIE, c);
    }
    res
}

fn is_local_host(host: &str) -> bool {
    let name = if host.starts_with('[') { host.split(']').next().map(|s| &s[1..]) } else { host.split(':').next() };
    matches!(name, Some("localhost" | "127.0.0.1" | "::1"))
}

/// "192.168.1.5:4871". Names are refused: one could be pointed here from outside.
fn is_private_address(host: &str) -> bool {
    let ip = host.rsplit_once(':').map_or(host, |(ip, _)| ip).trim_start_matches('[').trim_end_matches(']');
    match ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_private() || a.is_link_local() || a.is_loopback(),
        Ok(IpAddr::V6(a)) => a.is_unique_local() || a.is_unicast_link_local() || a.is_loopback(),
        Err(_) => false,
    }
}

/// Rightmost forwarded address: the one our own proxy added.
fn client_ip(app: &AppInner, peer: SocketAddr, h: &HeaderMap) -> IpAddr {
    app.config
        .trust_proxy
        .then(|| h.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?.rsplit(',').next()?.trim().parse().ok())
        .flatten()
        .unwrap_or(peer.ip())
}

async fn app_info(State(app): State<App>) -> Json<serde_json::Value> {
    let hosted = app.service.hosted();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "hosted": hosted.map(|h| json!({ "maxFile": h.max_file, "maxJobs": h.max_open_jobs, "keepSeconds": h.keep.as_secs() })),
        "browsers": BROWSERS,
        "desktop": false,
        "remote": app.config.phone.is_some(),
        "gpu": app.service.gpu().await,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveBody {
    input: String,
    #[serde(default)]
    whole_page: bool,
    #[serde(default)]
    search_on: Option<String>,
}

async fn resolve(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<ResolveBody>,
) -> Reply<Json<Resolved>> {
    if app.service.hosted().is_some() && !app.within_rate(client_ip(&app, peer, &headers)) {
        return Err(app.err(Error::Limit("That was a lot of links at once. Wait a moment and try again.".into())));
    }
    let _permit = app.resolving.acquire().await.map_err(|_| app.err(Error::Canceled))?;
    app.service.resolve(&b.input, b.whole_page, b.search_on.as_deref()).await.map(Json).map_err(|e| app.err(e))
}

#[derive(Deserialize)]
struct PairBody {
    key: String,
}

async fn pair(State(app): State<App>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Json(b): Json<PairBody>) -> Response {
    let refuse = |m: &str| (StatusCode::UNAUTHORIZED, Json(json!({ "code": "pair", "message": m }))).into_response();
    match &app.config.phone {
        Some(_) if !app.within_rate(peer.ip()) => refuse("That was tried too often. Wait a moment."),
        Some(key) if key.fits(&b.key) => {
            let cookie = format!("ofa_phone={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000", key.get());
            ([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response()
        }
        Some(_) => refuse("This code is no longer valid. Scan the one on your computer again."),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Paths on this computer are nobody else's business.
fn for_phone(app: &AppInner, mut job: Job) -> Job {
    if app.config.phone.is_some() {
        job.input = None;
        job.more.clear();
        for f in &mut job.files {
            f.path = None;
        }
    }
    job
}

async fn jobs(State(app): State<App>, Extension(o): Extension<Owner>) -> Json<Vec<Job>> {
    Json(app.service.jobs(&o.0).into_iter().map(|j| for_phone(&app, j)).collect())
}

async fn add(State(app): State<App>, Extension(o): Extension<Owner>, Json(mut b): Json<Vec<NewJob>>) -> Reply<Json<Vec<Job>>> {
    if app.config.phone.is_some() {
        // Otherwise a phone could read any file here by converting it, or write anywhere.
        for n in &mut b {
            n.input = None;
            n.more.clear();
            n.options.folder = None;
        }
    }
    let added = app.service.add(&o.0, b).map_err(|e| app.err(e))?;
    Ok(Json(added.into_iter().map(|j| for_phone(&app, j)).collect()))
}

async fn pause(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<StatusCode> {
    app.service.pause(&o.0, &id).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

async fn resume(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<StatusCode> {
    app.service.resume(&o.0, &id).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

async fn keep_anyway(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<StatusCode> {
    app.service.keep_anyway(&o.0, &id).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

async fn stop(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<StatusCode> {
    app.service.stop_and_save(&o.0, &id).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

#[derive(Deserialize)]
struct OrderBody {
    to: Move,
}

async fn reorder(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>, Json(b): Json<OrderBody>) -> Reply<StatusCode> {
    app.service.reorder(&o.0, &id, b.to).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WhenBody {
    start_at: i64,
}

async fn reschedule(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>, Json(b): Json<WhenBody>) -> Reply<StatusCode> {
    app.service.reschedule(&o.0, &id, b.start_at).map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

/// The shelf of copied links belongs to the app on one's own computer.
fn not_hosted(app: &AppInner) -> Reply<()> {
    if app.service.hosted().is_some() { Err(app.err(Error::NotFound)) } else { Ok(()) }
}

async fn caught(State(app): State<App>) -> Reply<Json<Vec<Caught>>> {
    not_hosted(&app)?;
    Ok(Json(app.service.caught()))
}

#[derive(Deserialize)]
struct TakeBody {
    url: String,
    #[serde(default)]
    download: bool,
}

async fn take(State(app): State<App>, Json(b): Json<TakeBody>) -> Reply<StatusCode> {
    not_hosted(&app)?;
    let url = parse_link(&b.url).ok_or_else(|| app.err(Error::invalid("That is not a link")))?;
    let service = app.service.clone();
    tokio::spawn(async move { service.take_link(&url, b.download, false).await });
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
struct IdsBody {
    ids: Vec<String>,
}

async fn download_caught(State(app): State<App>, Json(b): Json<IdsBody>) -> Reply<Json<usize>> {
    not_hosted(&app)?;
    app.service.download_caught(&b.ids).await.map(Json).map_err(|e| app.err(e))
}

async fn drop_caught(State(app): State<App>, Json(b): Json<IdsBody>) -> Reply<StatusCode> {
    not_hosted(&app)?;
    app.service.drop_caught(&b.ids);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct RemoveQuery {
    #[serde(default)]
    files: bool,
}

async fn remove(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>, Query(q): Query<RemoveQuery>) -> Reply<StatusCode> {
    app.service.remove(&o.0, &id, q.files).await.map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

async fn file(State(app): State<App>, Extension(o): Extension<Owner>, Path((id, n)): Path<(String, usize)>, req: Request) -> Reply<Response> {
    let f = app.service.file(&o.0, &id, n).map_err(|e| app.err(e))?;
    let path = f.path.ok_or_else(|| app.err(Error::NotFound))?;
    let mut res = ServeFile::new(path).oneshot(req).await.map(|r| r.map(Body::new)).unwrap_or_else(|e: Infallible| match e {});
    if res.status().is_success() {
        let h = res.headers_mut();
        let disposition = format!("attachment; filename*=UTF-8''{}", percent_encode(&f.name));
        if let Ok(v) = HeaderValue::from_str(&disposition) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
        // Whatever was downloaded must never run as a page of this site.
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"));
        // Keeps the compression layer away, which would lose the length.
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("identity"));
    }
    Ok(res)
}

fn percent_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

async fn events(State(app): State<App>, Extension(o): Extension<Owner>) -> Sse<impl Stream<Item = Result<sse::Event, Infallible>>> {
    let rx = app.service.subscribe();
    let stream = futures_util::stream::unfold((rx, o, true), move |(mut rx, o, first)| {
        let app = app.clone();
        async move {
            // Tells the page to reload its list: nothing may be missed in between.
            let resync = || sse::Event::default().data(r#"{"type":"resync"}"#);
            if first {
                return Some((Ok(resync()), (rx, o, false)));
            }
            loop {
                match rx.recv().await {
                    Ok(e) if e.owner().is_none_or(|w| w == o.0) => {
                        let e = match e {
                            Event::Job { job } => Event::Job { job: Box::new(for_phone(&app, *job)) },
                            e => e,
                        };
                        let event = sse::Event::default().json_data(&e).unwrap_or_else(|_| resync());
                        return Some((Ok(event), (rx, o, false)));
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        return Some((Ok(resync()), (rx, o, false)));
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn settings(State(app): State<App>) -> Json<Settings> {
    let mut s = app.service.settings();
    if app.service.hosted().is_some() || app.config.phone.is_some() {
        s = Settings { download_dir: "".into(), proxy: None, cookies_from: None, watched: Vec::new(), ..s };
    }
    Json(s)
}

async fn default_settings(State(app): State<App>) -> Json<Settings> {
    let download_dir = if app.service.hosted().is_some() { "".into() } else { Settings::default().download_dir };
    Json(Settings { download_dir, ..Settings::default() })
}

async fn set_settings(State(app): State<App>, Json(s): Json<Settings>) -> Reply<Json<Settings>> {
    app.service.set_settings(s).map(Json).map_err(|e| app.err(e))
}

async fn tools(State(app): State<App>) -> Json<Vec<ToolStatus>> {
    let mut all = app.service.tools().await;
    if app.config.phone.is_some() {
        for t in &mut all {
            (t.path, t.installable) = (None, false);
        }
    }
    Json(all)
}

// ---- choosing a folder -------------------------------------------------------

#[derive(Deserialize)]
struct FolderQuery {
    path: Option<PathBuf>,
}

#[derive(Deserialize)]
struct NewFolder {
    parent: PathBuf,
    name: String,
}

async fn folders(State(app): State<App>, Query(q): Query<FolderQuery>) -> Reply<Json<Listing>> {
    if app.service.hosted().is_some() {
        return Err(app.err(Error::Blocked));
    }
    let usual = ofa_core::paths::default_download_dir();
    folders::list(q.path.as_deref().filter(|p| !p.as_os_str().is_empty()), &usual).map(Json).map_err(|e| app.err(e))
}

async fn new_folder(State(app): State<App>, Json(b): Json<NewFolder>) -> Reply<Json<PathBuf>> {
    if app.service.hosted().is_some() {
        return Err(app.err(Error::Blocked));
    }
    folders::create(&b.parent, &b.name).map(Json).map_err(|e| app.err(e))
}

// ---- files people send, to convert or join them ----------------------------

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

async fn upload(
    State(app): State<App>,
    Extension(o): Extension<Owner>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(q): Query<UploadQuery>,
    req: Request,
) -> Reply<Json<serde_json::Value>> {
    if app.service.hosted().is_some() && !app.within_rate(client_ip(&app, peer, req.headers())) {
        return Err(app.err(Error::Limit("That was a lot at once. Wait a moment and try again.".into())));
    }
    let (id, path, limit) = app.service.new_upload(&o.0, &q.name).await.map_err(|e| app.err(e))?;
    let received = receive(req.into_body(), &path, limit).await;
    let media = match received {
        Ok(()) => app.service.inspect_upload(&o.0, &id).await,
        Err(e) => Err(e),
    };
    match media {
        Ok(m) => Ok(Json(json!({ "id": id, "name": q.name, "media": m }))),
        Err(e) => {
            let _ = tokio::fs::remove_file(&path).await;
            Err(app.err(e))
        }
    }
}

async fn receive(body: Body, path: &std::path::Path, limit: Option<u64>) -> Result<(), Error> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::File::create(path).await?;
    let mut stream = body.into_data_stream();
    let mut got = 0;
    while let Some(chunk) = futures_util::StreamExt::next(&mut stream).await {
        let chunk = chunk.map_err(|_| Error::invalid("The file did not arrive completely"))?;
        got += chunk.len() as u64;
        if limit.is_some_and(|l| got > l) {
            return Err(Error::download(ErrorCode::TooLarge, "The file is larger than this server allows"));
        }
        file.write_all(&chunk).await?;
    }
    Ok(file.sync_all().await?)
}

async fn inspect_upload(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<Json<Media>> {
    app.service.inspect_upload(&o.0, &id).await.map(Json).map_err(|e| app.err(e))
}

async fn drop_upload(State(app): State<App>, Extension(o): Extension<Owner>, Path(id): Path<String>) -> Reply<StatusCode> {
    app.service.drop_upload(&o.0, &id).await.map(|()| StatusCode::NO_CONTENT).map_err(|e| app.err(e))
}

// ---- following --------------------------------------------------------------

async fn follows(State(app): State<App>) -> Json<Vec<Follow>> {
    Json(app.service.follows())
}

async fn follow(State(app): State<App>, Json(mut n): Json<NewFollow>) -> Reply<Json<Vec<Follow>>> {
    if app.config.phone.is_some() {
        n.options.folder = None;
    }
    app.service.follow(n).await.map(Json).map_err(|e| app.err(e))
}

async fn unfollow(State(app): State<App>, Path(id): Path<String>) -> Reply<Json<Vec<Follow>>> {
    app.service.unfollow(&id).map(Json).map_err(|e| app.err(e))
}

async fn check_follow(State(app): State<App>, Path(id): Path<String>) -> Reply<Json<usize>> {
    app.service.check_follow(&id).await.map(Json).map_err(|e| app.err(e))
}

async fn pause_follow(State(app): State<App>, Path(id): Path<String>) -> Reply<Json<Vec<Follow>>> {
    app.service.pause_follow(&id, true).map(Json).map_err(|e| app.err(e))
}

async fn continue_follow(State(app): State<App>, Path(id): Path<String>) -> Reply<Json<Vec<Follow>>> {
    app.service.pause_follow(&id, false).map(Json).map_err(|e| app.err(e))
}

async fn install(State(app): State<App>, Path(tool): Path<Tool>) -> Reply<Json<Vec<ToolStatus>>> {
    app.service.install_tool(tool).await.map(Json).map_err(|e| app.err(e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Method;
    use http_body_util::BodyExt;
    use ofa_core::Hosted;

    async fn app(hosted: bool) -> (tempfile::TempDir, Router) {
        let d = tempfile::tempdir().unwrap();
        let s = Service::open(d.path().to_path_buf(), hosted.then(Hosted::default)).await.unwrap();
        (d, router(s, Config::default()))
    }

    async fn call(app: &Router, method: Method, path: &str, headers: &[(&str, &str)], body: &str) -> Response {
        let mut r = Request::builder().method(method).uri(path).header("content-type", "application/json");
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        let mut r = r.body(Body::from(body.to_string())).unwrap();
        r.extensions_mut().insert(ConnectInfo(SocketAddr::from(([1, 2, 3, 4], 5))));
        app.clone().oneshot(r).await.unwrap()
    }

    #[tokio::test]
    async fn local_mode_refuses_rebinding_and_cross_site() {
        let (_d, a) = app(false).await;
        let ok = ("host", "localhost:8080");
        let status = async |h: &[(&str, &str)], m: Method| call(&a, m, "/api/jobs", h, "[]").await.status().as_u16();
        assert_eq!(status(&[ok], Method::GET).await, 200);
        assert_eq!(status(&[("host", "[::1]:80")], Method::GET).await, 200);
        assert_eq!(status(&[("host", "evil.com")], Method::GET).await, 403);
        assert_eq!(status(&[("host", "localhost.evil.com")], Method::GET).await, 403);
        assert_eq!(status(&[ok, ("sec-fetch-site", "cross-site")], Method::GET).await, 403);
        assert_eq!(status(&[ok, ("sec-fetch-site", "same-site")], Method::GET).await, 403);
        assert_eq!(status(&[ok, ("x-ofa", "1"), ("origin", "http://evil.com")], Method::POST).await, 403);
        assert_eq!(status(&[ok, ("x-ofa", "1"), ("origin", "null")], Method::POST).await, 403);
        assert_eq!(status(&[ok], Method::POST).await, 403);
        assert_eq!(status(&[ok, ("x-ofa", "1"), ("origin", "http://localhost:8080")], Method::POST).await, 400);
    }

    #[tokio::test]
    async fn visitors_are_separate_and_secrets_stay_secret() {
        let (_d, a) = app(true).await;
        let first = call(&a, Method::GET, "/api/jobs", &[("host", "dl.example")], "").await;
        let cookie = first.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let body = r#"[{"url":"https://example.com/a.zip","startAt":99999999999,"options":{"output":{"type":"file"},"folder":"/etc"}}]"#;
        let r = call(&a, Method::POST, "/api/jobs", &[("host", "dl.example"), ("x-ofa", "1"), ("cookie", &cookie)], body).await;
        assert_eq!(r.status(), 200);
        let text = String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        assert!(!text.contains(&cookie[4..]), "the session secret leaked");
        assert!(text.contains(r#""folder":null"#), "{text}");
        let other = call(&a, Method::GET, "/api/jobs", &[("host", "dl.example")], "").await;
        assert_eq!(other.into_body().collect().await.unwrap().to_bytes(), "[]");
        let r =
            call(&a, Method::PUT, "/api/settings", &[("host", "dl.example"), ("x-ofa", "1")], &serde_json::to_string(&Settings::default()).unwrap())
                .await;
        assert_eq!(r.status(), 400);
        let r = call(&a, Method::POST, "/api/tools/ytDlp/install", &[("host", "dl.example"), ("x-ofa", "1")], "").await;
        assert_eq!(r.status(), 400);
    }

    #[tokio::test]
    async fn hosted_rate_limit_and_ssrf() {
        let (_d, a) = app(true).await;
        let h = [("host", "dl.example"), ("x-ofa", "1")];
        let body = r#"{"input":"http://169.254.169.254/latest/meta-data"}"#;
        for _ in 0..20 {
            assert_eq!(call(&a, Method::POST, "/api/resolve", &h, body).await.status(), 403);
        }
        assert_eq!(call(&a, Method::POST, "/api/resolve", &h, body).await.status(), 429);
    }

    #[tokio::test]
    async fn pages_carry_security_headers() {
        let (_d, a) = app(false).await;
        let r = call(&a, Method::GET, "/", &[("host", "localhost")], "").await;
        assert!(r.headers().contains_key("content-security-policy"));
        assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    }

    async fn phone_app() -> (tempfile::TempDir, Router, Key) {
        let d = tempfile::tempdir().unwrap();
        let s = Service::open(d.path().to_path_buf(), None).await.unwrap();
        let key = Key::load(d.path()).unwrap();
        (d, router(s, Config { phone: Some(key.clone()), ..Config::default() }), key)
    }

    #[tokio::test]
    async fn only_paired_phones_get_in() {
        let (d, a, key) = phone_app().await;
        let at = ("host", "192.168.1.5:4871");
        assert_eq!(call(&a, Method::GET, "/api/jobs", &[at], "").await.status(), 401);
        assert_eq!(call(&a, Method::GET, "/api/jobs", &[at, ("cookie", "ofa_phone=guess")], "").await.status(), 401);
        let body = |k: &str| format!(r#"{{"key":"{k}"}}"#);
        assert_eq!(call(&a, Method::POST, "/api/pair", &[at, ("x-ofa", "1")], &body(&"0".repeat(64))).await.status(), 401);
        assert_eq!(call(&a, Method::POST, "/api/pair", &[at], &body(&key.get())).await.status(), 403, "another website's form");
        let r = call(&a, Method::POST, "/api/pair", &[at, ("x-ofa", "1")], &body(&key.get())).await;
        assert_eq!(r.status(), 204);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
        let cookie = ("cookie", set.split(';').next().unwrap());
        assert_eq!(call(&a, Method::GET, "/api/jobs", &[at, cookie], "").await.status(), 200);
        for host in ["evil.com", "localhost", "192.168.1.5.evil.com", "8.8.8.8:4871", "mymac.local"] {
            assert_eq!(call(&a, Method::GET, "/api/jobs", &[("host", host), cookie], "").await.status(), 403, "{host}");
        }
        key.renew(d.path()).unwrap();
        assert_eq!(call(&a, Method::GET, "/api/jobs", &[at, cookie], "").await.status(), 401, "renewing turns phones away");
    }

    #[tokio::test]
    async fn phones_cannot_touch_this_computer() {
        let (d, a, key) = phone_app().await;
        let c = format!("ofa_phone={}", key.get());
        let h = [("host", "192.168.1.5:4871"), ("x-ofa", "1"), ("cookie", c.as_str())];
        let settings = serde_json::to_string(&Settings::default()).unwrap();
        assert_eq!(call(&a, Method::PUT, "/api/settings", &h, &settings).await.status(), 403);
        assert_eq!(call(&a, Method::POST, "/api/tools/ytDlp/install", &h, "").await.status(), 403);
        let secret = d.path().join("secret.mp4");
        std::fs::write(&secret, "x").unwrap();
        let body = serde_json::json!([{ "url": "", "input": secret, "more": [secret] }]).to_string();
        assert_eq!(call(&a, Method::POST, "/api/jobs", &h, &body).await.status(), 400);
        let body = r#"[{"url":"https://example.com/a.zip","startAt":99999999999,"options":{"output":{"type":"file"},"folder":"/etc"}}]"#;
        let r = call(&a, Method::POST, "/api/jobs", &h, body).await;
        let text = String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        assert!(text.contains(r#""folder":null"#), "{text}");
        assert_eq!(call(&a, Method::GET, "/api/folders", &h, "").await.status(), 403);
        let (_d2, public) = app(true).await;
        assert_eq!(call(&public, Method::GET, "/api/folders", &[("host", "dl.example")], "").await.status(), 403);
        for id in ["../phone-key", "..%2Fphone-key", "%2Fetc%2Fpasswd", ".hidden"] {
            let r = call(&a, Method::GET, &format!("/api/uploads/{id}"), &h, "").await;
            assert!(r.status() == 404 || r.status() == 400, "{id} {}", r.status());
        }
    }

    /// A playlist can name other files. Sent as a "video", it must not make the
    /// converter read them.
    #[tokio::test]
    async fn uploads_cannot_make_the_converter_read_other_files() {
        for hosted in [true, false] {
            let (d, a) = app(hosted).await;
            let secret = d.path().join("secret.txt");
            std::fs::write(&secret, "top secret").unwrap();
            let h = [("host", "localhost"), ("x-ofa", "1")];
            for (name, body) in [
                ("a.m3u8", format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nfile://{}\n#EXT-X-ENDLIST\n", secret.display())),
                ("a.mp4", format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n{}\n#EXT-X-ENDLIST\n", secret.display())),
                ("a.ffconcat", format!("ffconcat version 1.0\nfile {}\n", secret.display())),
                ("a.mkv", "just text".to_string()),
            ] {
                let r = call(&a, Method::POST, &format!("/api/uploads?name={name}"), &h, &body).await;
                assert_eq!(r.status(), 422, "{name}");
            }
            let left = std::fs::read_dir(d.path().join("uploads")).unwrap().flatten().flat_map(|e| std::fs::read_dir(e.path()).unwrap()).count();
            assert_eq!(left, 0, "refused files stay behind");
        }
    }
}
