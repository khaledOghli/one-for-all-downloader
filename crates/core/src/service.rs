//! The queue: accepts jobs, runs as many as allowed, and tells everyone about it.

use crate::error::ErrorCode;
use crate::model::{Batch, Caught, Cookie, Edit, Follow, MediaInfo, Move, NewFollow, Setup};
use crate::model::{
    Clip, CollectionSource, Container, EntryKind, Event, FileInfo, Job, JobError, JobState, NewJob, Options, Output, OutputFile, Progress, Resolved,
    Settings,
};
use crate::net::{Clients, GuardProxy, Policy};
use crate::paths::{claim_path, move_file, safe_file_name, safe_name, write_private};
use crate::safety;
use crate::store::Store;
use crate::tools::{Tool, ToolStatus, Tools};
use crate::{Error, Result, convert, create, direct, gallery, sniff, squeeze, ytdlp};
use chrono::{Datelike, Timelike};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;
use url::Url;

/// Limits that apply when strangers can reach this server.
#[derive(Debug, Clone)]
pub struct Hosted {
    pub max_file: u64,
    pub max_open_jobs: usize,
    pub max_running_per_owner: usize,
    /// Finished files are deleted after this long.
    pub keep: Duration,
    /// Space all visitors together may use.
    pub disk_quota: u64,
}

impl Default for Hosted {
    fn default() -> Self {
        Self { max_file: 2 << 30, max_open_jobs: 20, max_running_per_owner: 2, keep: Duration::from_secs(2 * 3600), disk_quota: 50 << 30 }
    }
}

pub const LOCAL_OWNER: &str = "local";
const CACHE_FOR: Duration = Duration::from_secs(10 * 60);
/// Seconds to wait before trying again by itself.
/// A slow or patchy network, or none for a while, gets eight more tries over about an hour;
/// what arrived stays, and each try goes on from there.
const RETRY_AFTER: [i64; 8] = [10, 30, 60, 120, 300, 600, 1200, 1800];
const MAX_JOBS_PER_CALL: usize = 500;

pub(crate) struct Inner {
    pub(crate) data: PathBuf,
    pub(crate) hosted: Option<Hosted>,
    pub(crate) store: Store,
    pub(crate) tools: Tools,
    pub(crate) settings: RwLock<Settings>,
    pub(crate) clients: RwLock<Clients>,
    pub(crate) guard: Option<GuardProxy>,
    pub(crate) limiter: Arc<direct::Limiter>,
    pub(crate) jobs: RwLock<HashMap<String, Job>>,
    pub(crate) follows: RwLock<Vec<Follow>>,
    pub(crate) caught: RwLock<Vec<Caught>>,
    /// One look at a time, however it was asked for.
    pub(crate) looking: tokio::sync::Mutex<()>,
    pub(crate) running: RwLock<HashMap<String, CancellationToken>>,
    /// Ends the fetching of a live stream but not the job.
    pub(crate) stops: RwLock<HashMap<String, CancellationToken>>,
    pub(crate) events: broadcast::Sender<Event>,
    pub(crate) wake: Notify,
    pub(crate) setup: watch::Sender<Setup>,
    pub(crate) shutdown: CancellationToken,
    /// Held for as long as this process owns the data folder.
    pub(crate) _lock: std::fs::File,
}

#[derive(Clone)]
pub struct Service(pub(crate) Arc<Inner>);

pub(crate) fn read<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(PoisonError::into_inner)
}
pub(crate) fn write<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(PoisonError::into_inner)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().cast_signed())
}

impl Service {
    pub async fn open(data: PathBuf, hosted: Option<Hosted>) -> Result<Self> {
        tokio::fs::create_dir_all(&data).await?;
        let lock = lock(&data).await?;
        let store = Store::open(&data.join("ofa.db"))?;
        let mut settings = store.settings()?.unwrap_or_default();
        if hosted.is_some() {
            settings = Settings { download_dir: std::path::absolute(data.join("files"))?, proxy: None, cookies_from: None, ..settings };
        }
        let policy = if hosted.is_some() { Policy::PublicOnly } else { Policy::Any };
        let clients = Clients::new(policy, settings.proxy.as_deref())?;
        let guard = if hosted.is_some() { Some(GuardProxy::start(policy).await?) } else { None };
        let limiter = Arc::new(direct::Limiter::default());
        limiter.set(settings.speed_limit);

        let mut jobs = HashMap::new();
        for mut job in store.jobs()? {
            // Whatever was interrupted waits for the person, unless they said otherwise
            // or it was only waiting for its hours.
            let waiting = job.state == JobState::Queued && hosted.is_none();
            let carry_on = hosted.is_none() && (settings.carry_on || waiting && settings.hours.on && !job.urgent);
            if job.state.is_active() || waiting {
                job.state = if carry_on { JobState::Queued } else { JobState::Paused };
                store.save(&job)?;
            }
            jobs.insert(job.id.clone(), job);
        }
        let follows = store.follows()?;
        let service = Self(Arc::new(Inner {
            tools: Tools::new(&data),
            data,
            hosted,
            store,
            settings: RwLock::new(settings),
            clients: RwLock::new(clients),
            guard,
            limiter,
            jobs: RwLock::new(jobs),
            follows: RwLock::new(follows),
            caught: RwLock::default(),
            looking: tokio::sync::Mutex::default(),
            running: RwLock::default(),
            stops: RwLock::default(),
            events: broadcast::channel(1024).0,
            wake: Notify::new(),
            setup: watch::Sender::default(),
            shutdown: CancellationToken::new(),
            _lock: lock,
        }));
        tokio::spawn(service.clone().run());
        tokio::spawn(service.clone().keep_following());
        tokio::spawn(service.clone().keep_watching());
        Ok(service)
    }

    pub fn data_dir(&self) -> &Path {
        &self.0.data
    }

    pub fn hosted(&self) -> Option<&Hosted> {
        self.0.hosted.as_ref()
    }

    /// Whether anything is being downloaded or converted.
    pub fn busy(&self) -> bool {
        !read(&self.0.running).is_empty()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    /// Stops everything; parts stay on disk so downloads can continue later.
    pub async fn shutdown(&self) {
        self.0.shutdown.cancel();
        for token in read(&self.0.running).values() {
            token.cancel();
        }
        for _ in 0..50 {
            if read(&self.0.running).is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    // ---- settings and tools -------------------------------------------------

    pub fn settings(&self) -> Settings {
        read(&self.0.settings).clone()
    }

    pub fn set_settings(&self, s: Settings) -> Result<Settings> {
        if self.0.hosted.is_some() {
            return Err(Error::invalid("Settings on this server are managed by its owner"));
        }
        s.validate()?;
        let clients = Clients::new(Policy::Any, s.proxy.as_deref())?;
        self.0.store.save_settings(&s)?;
        *write(&self.0.clients) = clients;
        *write(&self.0.settings) = s.clone();
        self.0.limiter.set(self.speed_now());
        self.0.wake.notify_one();
        Ok(s)
    }

    pub async fn tools(&self) -> Vec<ToolStatus> {
        let mut all = self.0.tools.status().await;
        if self.0.hosted.is_some() {
            for t in &mut all {
                t.path = None;
                t.installable = false;
            }
        }
        all
    }

    pub async fn gpu(&self) -> convert::Gpu {
        convert::gpu(&self.0.tools).await
    }

    /// What is inside a local file, for the converter.
    pub async fn inspect(&self, path: &Path) -> Result<convert::Media> {
        if self.0.hosted.is_some() {
            return Err(Error::Blocked);
        }
        convert::probe(&self.0.tools, path).await
    }

    pub async fn install_tool(&self, tool: Tool) -> Result<Vec<ToolStatus>> {
        if self.0.hosted.is_some() {
            return Err(Error::invalid("Tools on this server are managed by its owner"));
        }
        let client = self.clients().file;
        self.0.tools.install(&client, tool, |_| ()).await?;
        Ok(self.announce_tools().await)
    }

    async fn announce_tools(&self) -> Vec<ToolStatus> {
        let tools = self.tools().await;
        let _ = self.0.events.send(Event::Tools { tools: tools.clone() });
        tools
    }

    fn set_setup(&self, s: Setup) {
        let _ = self.0.events.send(Event::Setup(s.clone()));
        self.0.setup.send_replace(s);
    }

    /// Fetches the helpers that are not there yet. Required ones first, so
    /// downloads can start while the optional one is still on its way.
    pub async fn install_missing(&self, report: impl Fn(&Setup)) -> Result<()> {
        let missing = self.0.tools.missing();
        if self.0.hosted.is_some() || missing.is_empty() {
            return Ok(());
        }
        for tool in missing {
            let show = |percent, error| {
                let s = Setup { active: tool != Tool::GalleryDl, name: Some(tool.label()), percent, error };
                report(&s);
                self.set_setup(s);
            };
            show(0, None);
            let client = self.clients().file;
            if let Err(e) = self.0.tools.install(&client, tool, |p| show(p, None)).await {
                self.set_setup(Setup { active: false, name: Some(tool.label()), percent: 0, error: Some(self.public_message(&e)) });
                return Err(e);
            }
        }
        self.set_setup(Setup::default());
        self.announce_tools().await;
        Ok(())
    }

    /// Sets up what is missing and keeps yt-dlp current, for as long as the app runs.
    /// Async only so that it cannot be called where there is no runtime to spawn on.
    pub async fn look_after_tools(&self) {
        if self.0.hosted.is_some() {
            return;
        }
        let s = self.clone();
        tokio::spawn(async move {
            let work = async {
                while let Err(e) = s.install_missing(|_| ()).await {
                    tracing::warn!("helpers could not be fetched: {e}");
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                s.0.tools.tidy();
                let checked = s.0.data.join("tools-checked");
                loop {
                    let age = std::fs::metadata(&checked).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                    if s.settings().update_tools && age.is_none_or(|a| a > Duration::from_secs(20 * 3600)) {
                        match s.0.tools.refresh(&s.clients().file).await {
                            Ok(changed) => {
                                let _ = std::fs::write(&checked, "");
                                if changed {
                                    tracing::info!("yt-dlp was updated");
                                    s.announce_tools().await;
                                }
                            }
                            Err(e) => tracing::debug!("no update check: {e}"),
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                }
            };
            tokio::select! {
                () = s.0.shutdown.cancelled() => {}
                () = work => {}
            }
        });
    }

    /// Waits while helpers are being fetched, so the first link pasted after
    /// installing just takes a little longer.
    async fn ready(&self) {
        let mut state = self.0.setup.subscribe();
        let _ = state.wait_for(|s| !s.active).await;
    }

    // ---- sign-ins from the app's own browser window -------------------------

    fn cookie_file(&self) -> PathBuf {
        self.0.data.join("cookies.txt")
    }

    pub fn signed_in(&self) -> bool {
        self.0.hosted.is_none() && self.cookie_file().is_file()
    }

    /// Keeps the cookies for later downloads; an empty list forgets them.
    pub fn save_cookies(&self, cookies: &[Cookie]) -> Result<()> {
        let file = self.cookie_file();
        if cookies.is_empty() {
            let _ = std::fs::remove_dir_all(self.0.data.join("cache"));
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        write_private(&file, netscape(cookies).as_bytes())
    }

    fn cookie_copy(&self) -> Option<Arc<ytdlp::CookieCopy>> {
        if !self.signed_in() {
            return None;
        }
        let dir = self.0.data.join("cache");
        std::fs::create_dir_all(&dir).ok()?;
        let copy = dir.join(format!("{}.cookies", uuid::Uuid::new_v4()));
        write_private(&copy, &std::fs::read(self.cookie_file()).ok()?).ok()?;
        Some(Arc::new(ytdlp::CookieCopy(copy)))
    }

    fn clients(&self) -> Clients {
        read(&self.0.clients).clone()
    }

    fn env(&self) -> ytdlp::Env {
        let s = self.settings();
        ytdlp::Env {
            proxy: self.0.guard.as_ref().map(GuardProxy::url).or(s.proxy),
            cookies_from: s.cookies_from,
            connections: s.connections,
            speed_limit: self.speed_now(),
            max_size: self.0.hosted.as_ref().map(|h| h.max_file),
            max_entries: if self.0.hosted.is_some() { 200 } else { 2000 },
            suffix: String::new(),
            avoid_convert: self.0.hosted.is_some(),
            fallback: 0,
            info: None,
            generic: false,
            referer: None,
            number_parts: s.number_parts,
            cookies: self.cookie_copy(),
        }
    }

    // ---- resolving ----------------------------------------------------------

    /// Works out what a link or search phrase leads to.
    pub async fn resolve(&self, input: &str, whole_page: bool, search_on: Option<&str>) -> Result<Resolved> {
        let input = input.trim();
        if input.is_empty() || input.len() > 4096 {
            return Err(Error::invalid("Paste a link or type something to search for"));
        }
        let Some(url) = parse_link(input) else {
            if !input.contains(char::is_whitespace) && input.contains("://") {
                return Err(Error::invalid("Only http and https links can be downloaded"));
            }
            let prefix = match search_on {
                Some("soundcloud") => "scsearch",
                _ => "ytsearch",
            };
            let query = format!("{prefix}24:{}", input.replace('\n', " "));
            self.ready().await;
            return ytdlp::resolve(&self.0.tools, &self.env(), &query, CollectionSource::Search).await.map(|r| r.0);
        };
        let clients = self.clients();
        clients.policy.check_url(&url)?;
        if whole_page {
            return Ok(Resolved::Collection(sniff::sniff(&clients, &url, 500).await?));
        }

        match tokio::time::timeout(Duration::from_secs(12), direct::probe(&clients.file, &url, None)).await {
            Ok(Ok(p)) if !p.is_page() && !p.is_manifest() => {
                return Ok(Resolved::File(FileInfo { name: p.name.clone(), ..p.info(url.as_str()) }));
            }
            // A document or an archive is not a video: the video reader would only
            // dress the refusal up as one.
            Ok(Err(e)) if plainly_a_file(&url) => return Err(e),
            _ => {}
        }
        self.ready().await;
        let mut first = ytdlp::resolve(&self.0.tools, &self.env(), url.as_str(), CollectionSource::Playlist).await;
        if let Err(e) = &first
            && reader_is_broken(e)
        {
            tracing::info!("the reader for this site failed ({e}), trying the universal one");
            let env = ytdlp::Env { generic: true, ..self.env() };
            // Only something that can really be fetched counts as a rescue.
            match ytdlp::resolve(&self.0.tools, &env, url.as_str(), CollectionSource::Playlist).await {
                Ok((Resolved::Media(m), raw)) if m.has_video || m.has_audio => first = Ok((Resolved::Media(m), raw)),
                Ok((Resolved::Collection(c), raw)) if !c.entries.is_empty() => first = Ok((Resolved::Collection(c), raw)),
                Ok(_) => {}
                Err(g) => tracing::debug!("universal reader: {g}"),
            }
        }
        if let Err(e) = &first
            && needs_another_door(e)
            && let Some(door) = other_door(&url)
            && let Ok((Resolved::Media(m), raw)) = ytdlp::resolve(&self.0.tools, &self.env(), &door, CollectionSource::Playlist).await
        {
            self.remember(&door, &raw).await;
            return Ok(Resolved::Media(MediaInfo { preview: m.preview.filter(|_| self.0.hosted.is_none()), ..m }));
        }
        match first {
            // Sites without an extractor, and posts that only hold pictures.
            Err(e) => {
                use ErrorCode::{BotCheck, GeoBlocked, LoginRequired, MissingTool, RateLimited, Unavailable, Unknown, Unsupported};
                if matches!(e.code(), Unsupported | Unknown | LoginRequired | BotCheck | MissingTool | Unavailable) {
                    match gallery::resolve(&self.0.tools, &self.env(), &url).await {
                        Ok(c) => return Ok(Resolved::Collection(c)),
                        // It knows the site, so its reason beats "unsupported".
                        Err(g) if e.code() == Unsupported && matches!(g.code(), LoginRequired | BotCheck | RateLimited | GeoBlocked) => {
                            return Err(g);
                        }
                        Err(g) => tracing::debug!("gallery-dl: {g}"),
                    }
                }
                // For the rest the extractor knows the page, and what it says is
                // more useful than the page's logo and icons.
                if matches!(e.code(), Unsupported | MissingTool | Unknown | LoginRequired | Unavailable)
                    && let Ok(mut c) = sniff::sniff(&clients, &url, 500).await
                {
                    // When an extractor knows the page but failed, only media the page
                    // itself offers counts as a rescue.
                    if !matches!(e.code(), Unsupported | MissingTool) {
                        c.entries.retain(|e| matches!(e.kind, EntryKind::Media | EntryKind::Video | EntryKind::Audio));
                    }
                    if !c.entries.is_empty() {
                        return Ok(Resolved::Collection(c));
                    }
                }
                Err(e)
            }
            Ok((mut found, raw)) => {
                if let Resolved::Media(m) = &mut found {
                    // Those links only work from the address that asked for them.
                    m.preview.take_if(|_| self.0.hosted.is_some());
                    self.remember(url.as_str(), &raw).await;
                }
                Ok(found)
            }
        }
    }

    fn cache_path(&self, url: &str) -> PathBuf {
        self.0.data.join("cache").join(format!("{}.json", hex::encode(Sha256::digest(url))))
    }

    /// Keeps what the site said for a while, so downloading can start at once.
    async fn remember(&self, url: &str, raw: &[u8]) {
        let path = self.cache_path(url);
        let saved = async {
            tokio::fs::create_dir_all(path.parent().unwrap_or(&path)).await.map_err(Error::from)?;
            // Answers for signed-in people contain their cookies.
            write_private(&path, raw)
        };
        if let Err(e) = saved.await {
            tracing::debug!("could not cache: {e}");
        }
    }

    /// Addresses inside expire, so only recent answers are used.
    async fn recall(&self, url: &str) -> Option<PathBuf> {
        let path = self.cache_path(url);
        let age = tokio::fs::metadata(&path).await.ok()?.modified().ok()?.elapsed().ok()?;
        (age < CACHE_FOR).then_some(path)
    }

    // ---- jobs ---------------------------------------------------------------

    pub fn jobs(&self, owner: &str) -> Vec<Job> {
        let mut all: Vec<_> = read(&self.0.jobs).values().filter(|j| j.owner == owner).map(|j| self.public(j)).collect();
        all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| a.id.cmp(&b.id)));
        all
    }

    pub fn job(&self, owner: &str, id: &str) -> Result<Job> {
        read(&self.0.jobs).get(id).filter(|j| j.owner == owner).cloned().ok_or(Error::NotFound)
    }

    /// What clients may see: a server never reveals its own paths.
    fn public(&self, job: &Job) -> Job {
        let mut job = job.clone();
        if self.0.hosted.is_some() {
            for f in &mut job.files {
                f.path = None;
            }
        }
        job
    }

    pub fn add(&self, owner: &str, new: Vec<NewJob>) -> Result<Vec<Job>> {
        if new.is_empty() || new.len() > MAX_JOBS_PER_CALL {
            return Err(Error::invalid(format!("Add between 1 and {MAX_JOBS_PER_CALL} downloads at a time")));
        }
        let created = now();
        let policy = self.clients().policy;
        let mut jobs = Vec::with_capacity(new.len());
        for (i, n) in new.into_iter().enumerate() {
            let mut options = n.options;
            options.edit.validate()?;
            if self.0.hosted.is_some() && (options.edit.loops > 3 || options.edit.steady) {
                return Err(Error::Limit("That is too much work for this server. The app on your own computer can do it.".into()));
            }
            if options.split_every > 24 * 60 {
                return Err(Error::invalid("A part can be up to a day long"));
            }
            let (mut input, mut more) = (n.input, n.more);
            let sent = !n.uploads.is_empty();
            if sent {
                let mut paths = n.uploads.iter().map(|u| self.upload(owner, u)).collect::<Result<Vec<_>>>()?.into_iter();
                (input, more) = (paths.next(), paths.collect());
            }
            if more.len() > 500 || !sent && more.iter().any(|p| self.0.hosted.is_some() || !p.is_absolute() || !p.is_file()) {
                return Err(Error::invalid("Those files cannot be joined here"));
            }
            let (url, host, name) = match &input {
                Some(path) => {
                    if !sent && (self.0.hosted.is_some() || !path.is_absolute() || !path.is_file()) {
                        return Err(Error::invalid("That file cannot be converted here"));
                    }
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    (String::new(), "This computer".to_string(), name)
                }
                None => {
                    let url = parse_link(&n.url)
                        .ok_or_else(|| Error::invalid(format!("“{}” is not a link", n.url.chars().take(80).collect::<String>())))?;
                    policy.check_url(&url)?;
                    let host = url.host_str().unwrap_or("Web").trim_start_matches("www.").to_string();
                    (url.to_string(), host, url.to_string())
                }
            };
            if self.0.hosted.is_some() {
                options.folder = None;
            }
            if options.output == Output::File && input.is_some() {
                return Err(Error::invalid("Choose a format to convert to"));
            }
            if options.output != Output::File && !(options.output == Output::Pdf && input.is_some()) {
                ytdlp::job_args(&options, &ytdlp::Env::default())?;
            }
            target_dir(Path::new("/"), &options)?;
            let start_at = n.start_at.filter(|t| *t > created);
            jobs.push(Job {
                // Sortable within a batch, unguessable overall.
                id: format!("{created:x}{i:03x}-{}", uuid::Uuid::new_v4().simple()),
                owner: owner.to_string(),
                title: n.title.filter(|t| !t.trim().is_empty()).unwrap_or(name).chars().take(300).collect(),
                site: n.site.unwrap_or(host),
                thumbnail: n.thumbnail.filter(|t| t.starts_with("http")),
                referer: n.referer.and_then(|r| Url::parse(&r).ok()).filter(|u| matches!(u.scheme(), "http" | "https")).map(String::from),
                url,
                input,
                more,
                options,
                state: if start_at.is_some() { JobState::Scheduled } else { JobState::Queued },
                created_at: created,
                finished_at: None,
                start_at,
                progress: Progress::default(),
                files: Vec::new(),
                error: None,
                note: None,
                safety: None,
                attempt: 0,
                rank: 0,
                urgent: false,
                batch: n
                    .batch
                    .filter(|b| !b.id.is_empty() && b.id.len() <= 64 && self.0.hosted.is_none())
                    .map(|b| Batch { title: b.title.chars().take(200).collect(), ..b }),
            });
        }
        {
            let mut all = write(&self.0.jobs);
            if let Some(h) = &self.0.hosted {
                let open = all.values().filter(|j| j.owner == owner && j.state != JobState::Failed).count();
                if open + jobs.len() > h.max_open_jobs {
                    return Err(Error::Limit(format!("You can have {} downloads here at a time. Remove some first.", h.max_open_jobs)));
                }
                let used: u64 = all.values().flat_map(|j| &j.files).map(|f| f.size).sum();
                if used >= h.disk_quota {
                    return Err(Error::Limit("The server is full right now. Try again a little later.".into()));
                }
            }
            for j in &jobs {
                self.0.store.save(j)?;
                all.insert(j.id.clone(), j.clone());
            }
        }
        for j in &jobs {
            self.emit(j);
        }
        self.0.wake.notify_one();
        Ok(jobs.iter().map(|j| self.public(j)).collect())
    }

    pub fn pause(&self, owner: &str, id: &str) -> Result<()> {
        self.update_owned(owner, id, |j| {
            if matches!(j.state, JobState::Queued | JobState::Scheduled) || j.state.is_active() {
                j.state = JobState::Paused;
                j.progress.speed = None;
                j.progress.eta = None;
            }
        })?;
        if let Some(t) = read(&self.0.running).get(id) {
            t.cancel();
        }
        Ok(())
    }

    /// Ends a recording and keeps what there is.
    pub fn stop_and_save(&self, owner: &str, id: &str) -> Result<()> {
        let job = self.job(owner, id)?;
        let stop = read(&self.0.stops).get(id).cloned();
        match stop.filter(|_| job.progress.live) {
            Some(t) => t.cancel(),
            None => return Err(Error::invalid("Only a live recording can be stopped and kept")),
        }
        Ok(())
    }

    /// Continues a paused job, retries a failed one, or starts a scheduled one now.
    pub fn resume(&self, owner: &str, id: &str) -> Result<()> {
        self.update_owned(owner, id, |j| {
            if matches!(j.state, JobState::Paused | JobState::Failed | JobState::Scheduled) {
                j.state = JobState::Queued;
                j.start_at = None;
                j.error = None;
                j.attempt = 0;
                j.urgent = true;
            } else if j.state == JobState::Queued {
                j.urgent = true;
            }
        })?;
        self.0.wake.notify_one();
        Ok(())
    }

    /// Saves a file that was held back as dangerous, because the person chose so.
    pub fn keep_anyway(&self, owner: &str, id: &str) -> Result<()> {
        self.update_owned(owner, id, |j| {
            if j.state == JobState::Failed && j.error.as_ref().is_some_and(|e| e.code == ErrorCode::Dangerous) {
                j.options.keep_risky = true;
                j.state = JobState::Queued;
                j.error = None;
                j.urgent = true;
            }
        })?;
        self.0.wake.notify_one();
        Ok(())
    }

    /// Changes when a paused, waiting or scheduled job is to start.
    pub fn reschedule(&self, owner: &str, id: &str, start_at: i64) -> Result<()> {
        if start_at <= now() {
            return Err(Error::invalid("Choose a time that has not passed yet"));
        }
        self.update_owned(owner, id, |j| {
            if !j.state.is_active() && j.state != JobState::Done {
                j.state = JobState::Scheduled;
                j.start_at = Some(start_at);
                j.error = None;
                j.attempt = 0;
                j.urgent = false;
            }
        })
    }

    /// Changes the place of a waiting job in the queue.
    pub fn reorder(&self, owner: &str, id: &str, to: Move) -> Result<()> {
        self.job(owner, id)?;
        let mut line: Vec<(i64, i64, String)> = read(&self.0.jobs)
            .values()
            .filter(|j| j.owner == owner && matches!(j.state, JobState::Queued | JobState::Scheduled | JobState::Paused))
            .map(|j| (-j.rank, j.created_at, j.id.clone()))
            .collect();
        line.sort();
        let Some(i) = line.iter().position(|x| x.2 == id) else {
            return Err(Error::invalid("Only what is still waiting can be moved"));
        };
        let target = match to {
            Move::First => 0,
            Move::Up => i.saturating_sub(1),
            Move::Down => (i + 1).min(line.len() - 1),
            Move::Last => line.len() - 1,
        };
        let moved = line.remove(i);
        line.insert(target, moved);
        let n = line.len();
        for (i, (rank, _, id)) in line.into_iter().enumerate() {
            let want = i64::try_from(n - i).unwrap_or(0);
            if -rank != want {
                self.update(&id, true, |j| j.rank = want);
            }
        }
        self.0.wake.notify_one();
        Ok(())
    }

    // ---- hours ----------------------------------------------------------------

    /// Whether the clock is inside the hours the person chose.
    fn in_hours(&self) -> bool {
        let h = &read(&self.0.settings).hours;
        if !h.on || self.0.hosted.is_some() {
            return true;
        }
        let t = chrono::Local::now();
        let minute = u16::try_from(t.hour() * 60 + t.minute()).unwrap_or(0);
        h.contains(u8::try_from(t.weekday().num_days_from_monday()).unwrap_or(0), minute)
    }

    /// Nothing but urgent jobs may start now.
    pub fn resting(&self) -> bool {
        !self.in_hours() && read(&self.0.settings).hours.slow == 0
    }

    fn speed_now(&self) -> u64 {
        let (limit, slow) = {
            let s = read(&self.0.settings);
            (s.speed_limit, s.hours.slow)
        };
        match slow {
            0 => limit,
            _ if self.in_hours() => limit,
            _ if limit == 0 => slow,
            _ => limit.min(slow),
        }
    }

    pub async fn remove(&self, owner: &str, id: &str, delete_files: bool) -> Result<()> {
        let job = read(&self.0.jobs).get(id).filter(|j| j.owner == owner).cloned().ok_or(Error::NotFound)?;
        write(&self.0.jobs).remove(id);
        self.drop_uploads_of(&job).await;
        self.0.store.delete(id)?;
        let token = read(&self.0.running).get(id).cloned();
        match token {
            Some(t) => t.cancel(), // the worker cleans up after itself
            None => self.clean_work(id).await,
        }
        if delete_files || self.0.hosted.is_some() {
            let local = self.0.hosted.is_none();
            // Temporary files, such as those of tests, have no business in the Trash.
            let scratch = std::env::temp_dir().canonicalize().unwrap_or_else(|_| std::env::temp_dir());
            for p in job.files.iter().filter_map(|f| f.path.clone()) {
                if !p.exists() {
                    continue;
                }
                // On a person's own computer it goes to the Trash or Recycle Bin, where it can
                // be taken back; a server deletes for good.
                let temporary = p.canonicalize().is_ok_and(|c| c.starts_with(&scratch));
                let trashed = local
                    && !temporary
                    && tokio::task::spawn_blocking({
                        let p = p.clone();
                        move || trash::delete(&p)
                    })
                    .await
                    .is_ok_and(|r| r.is_ok());
                if !trashed
                    && let Err(e) = tokio::fs::remove_file(&p).await
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::warn!("could not delete {}: {e}", p.display());
                }
            }
        }
        if self.0.hosted.is_some() {
            // Each job has a folder of its own there; only an empty one goes.
            let dir = self.settings().download_dir.join(id);
            let _ = tokio::fs::remove_dir(&dir).await;
        }
        let _ = self.0.events.send(Event::Removed { id: id.to_string(), owner: owner.to_string() });
        if let Some(b) = &job.batch {
            self.complete(owner, b).await;
        }
        Ok(())
    }

    /// The last one of a batch is there: write its list, join its files.
    async fn complete(&self, owner: &str, batch: &Batch) {
        let mut all: Vec<Job> =
            read(&self.0.jobs).values().filter(|j| j.owner == owner && j.batch.as_ref().is_some_and(|b| b.id == batch.id)).cloned().collect();
        if all.is_empty() || all.iter().any(|j| !matches!(j.state, JobState::Done | JobState::Failed)) {
            return;
        }
        all.sort_by_key(|j| (j.options.index, j.created_at, j.id.clone()));
        for j in &all {
            self.update(&j.id, true, |j| j.batch = None);
        }
        let media: Vec<PathBuf> = all
            .iter()
            .filter_map(|j| {
                j.files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .find(|p| matches!(sniff::kind_of(&p.to_string_lossy()), Some(EntryKind::Video | EntryKind::Audio)))
            })
            .filter(|p| p.is_file())
            .collect();
        let Some(first) = media.first() else { return };
        if batch.list
            && let Some(dir) = first.parent()
        {
            let mut text = String::from("#EXTM3U\n");
            for p in &media {
                // Lists sit beside their files, so they can be moved together.
                let name = p.strip_prefix(dir).unwrap_or(p).to_string_lossy();
                text.push_str(&format!("#EXTINF:-1,{}\n{name}\n", stem_of(p)));
            }
            let saved = async {
                let to = claim_path(dir, &format!("{}.m3u8", safe_name(&batch.title)))?;
                tokio::fs::write(&to, text).await.map_err(Error::from)
            };
            if let Err(e) = saved.await {
                tracing::warn!("the list could not be written: {e}");
            }
        }
        let sample = &all[0].options;
        if batch.join && media.len() > 1 && matches!(sample.output, Output::Video { .. } | Output::Audio { .. }) {
            let options = Options {
                output: sample.output.clone(),
                group: sample.group.clone(),
                folder: sample.folder.clone(),
                filename: Some(batch.title.clone()),
                embed_metadata: true,
                ..Options::default()
            };
            let job = NewJob {
                input: Some(first.clone()),
                more: media[1..].to_vec(),
                ..NewJob::link("", Some(format!("{} (in one file)", batch.title)), options)
            };
            if let Err(e) = self.add(owner, vec![job]) {
                tracing::warn!("the files could not be joined: {e}");
            }
        }
    }

    pub fn file(&self, owner: &str, id: &str, index: usize) -> Result<OutputFile> {
        self.job(owner, id)?.files.get(index).cloned().ok_or(Error::NotFound)
    }

    fn emit(&self, job: &Job) {
        let _ = self.0.events.send(Event::Job { job: Box::new(self.public(job)) });
    }

    fn update_owned(&self, owner: &str, id: &str, f: impl FnOnce(&mut Job)) -> Result<()> {
        self.job(owner, id)?;
        self.update(id, true, f);
        Ok(())
    }

    fn update(&self, id: &str, persist: bool, f: impl FnOnce(&mut Job)) -> Option<Job> {
        let job = {
            let mut jobs = write(&self.0.jobs);
            let job = jobs.get_mut(id)?;
            f(job);
            if persist && let Err(e) = self.0.store.save(job) {
                tracing::error!("could not save job: {e}");
            }
            job.clone()
        };
        self.emit(&job);
        Some(job)
    }

    // ---- the loop -----------------------------------------------------------

    async fn run(self) {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut last_sweep = Instant::now();
        loop {
            tokio::select! {
                () = self.0.shutdown.cancelled() => return,
                () = self.0.wake.notified() => {}
                _ = tick.tick() => {}
            }
            self.promote_scheduled();
            let speed = self.speed_now();
            if self.0.limiter.get() != speed {
                self.0.limiter.set(speed);
            }
            self.start_waiting();
            if last_sweep.elapsed() > Duration::from_secs(60) {
                last_sweep = Instant::now();
                self.sweep().await;
            }
        }
    }

    fn promote_scheduled(&self) {
        let t = now();
        let due: Vec<String> = read(&self.0.jobs)
            .values()
            .filter(|j| j.state == JobState::Scheduled && j.start_at.is_none_or(|s| s <= t))
            .map(|j| j.id.clone())
            .collect();
        for id in due {
            self.update(&id, true, |j| j.state = JobState::Queued);
        }
    }

    fn start_waiting(&self) {
        loop {
            let limit = read(&self.0.settings).parallel;
            let resting = self.resting();
            let next = {
                let running = read(&self.0.running);
                if running.len() >= limit {
                    return;
                }
                let jobs = read(&self.0.jobs);
                let busy = |owner: &str| running.keys().filter(|id| jobs.get(*id).is_some_and(|j| j.owner == owner)).count();
                let per_owner = self.0.hosted.as_ref().map_or(usize::MAX, |h| h.max_running_per_owner);
                jobs.values()
                    .filter(|j| {
                        j.state == JobState::Queued
                            && (!resting || j.urgent || j.input.is_some())
                            && !running.contains_key(&j.id)
                            && busy(&j.owner) < per_owner
                    })
                    .min_by(|a, b| (-a.rank, a.created_at, &a.id).cmp(&(-b.rank, b.created_at, &b.id)))
                    .map(|j| j.id.clone())
            };
            let Some(id) = next else { return };
            let token = self.0.shutdown.child_token();
            write(&self.0.running).insert(id.clone(), token.clone());
            let job = self.update(&id, true, |j| {
                j.state = JobState::Running;
                j.error = None;
                j.progress.step = None;
            });
            let service = self.clone();
            tokio::spawn(async move {
                if let Some(job) = job {
                    service.execute(job, token).await;
                }
                write(&service.0.running).remove(&id);
                write(&service.0.stops).remove(&id);
                service.0.wake.notify_one();
            });
        }
    }

    async fn sweep(&self) {
        if let Ok(old) = files_in(&self.0.data.join("cache")).await {
            for f in old {
                let age = tokio::fs::metadata(&f).await.ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
                if age.is_none_or(|a| a > CACHE_FOR) {
                    let _ = tokio::fs::remove_file(&f).await;
                }
            }
        }
        for dir in subdirs(&self.0.data.join("uploads")).await {
            let wanted: Vec<PathBuf> = read(&self.0.jobs).values().flat_map(|j| j.input.iter().chain(&j.more).cloned().collect::<Vec<_>>()).collect();
            for f in files_in(&dir).await.unwrap_or_default() {
                let age = tokio::fs::metadata(&f).await.ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
                if !wanted.contains(&f) && age.is_some_and(|a| a > Duration::from_secs(3 * 3600)) {
                    let _ = tokio::fs::remove_file(&f).await;
                }
            }
        }
        let Some(h) = &self.0.hosted else { return };
        let limit = now() - h.keep.as_secs().cast_signed();
        let old: Vec<(String, String)> = read(&self.0.jobs)
            .values()
            .filter(|j| !j.state.is_active() && j.finished_at.unwrap_or(j.created_at) < limit && j.start_at.is_none_or(|s| s < limit))
            .map(|j| (j.owner.clone(), j.id.clone()))
            .collect();
        for (owner, id) in old {
            let _ = self.remove(&owner, &id, true).await;
        }
    }

    fn work_dir(&self, id: &str) -> PathBuf {
        self.0.data.join("work").join(id)
    }

    async fn clean_work(&self, id: &str) {
        if let Err(e) = tokio::fs::remove_dir_all(self.work_dir(id)).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("could not clean up {id}: {e}");
        }
    }

    async fn execute(&self, job: Job, cancel: CancellationToken) {
        let id = job.id.clone();
        match self.perform(&job, &cancel).await {
            Ok((files, note)) => {
                self.clean_work(&id).await;
                self.drop_uploads_of(&job).await;
                let size = files.iter().map(|f| f.size).sum();
                let updated = self.update(&id, true, |j| {
                    j.state = JobState::Done;
                    j.finished_at = Some(now());
                    j.files.clone_from(&files);
                    j.note = note;
                    j.attempt = 0;
                    j.error = None;
                    j.progress = Progress { downloaded: size, total: Some(size), ..Progress::default() };
                });
                if let Some(b) = updated.as_ref().and_then(|j| j.batch.as_ref()) {
                    self.complete(&job.owner, b).await;
                }
                if self.settings().clear_finished && self.0.hosted.is_none() && updated.is_some() && job.batch.is_none() {
                    let _ = self.remove(&job.owner, &id, false).await;
                    return;
                }
                // Removed while the last step was running.
                if updated.is_none() {
                    for p in files.iter().filter_map(|f| f.path.as_deref()) {
                        let _ = tokio::fs::remove_file(p).await;
                    }
                }
            }
            Err(Error::Canceled) => {
                let still_there = self.update(&id, true, |j| {
                    if j.state.is_active() {
                        j.state = JobState::Paused;
                    }
                    j.progress.speed = None;
                    j.progress.eta = None;
                });
                if still_there.is_none() {
                    self.clean_work(&id).await;
                }
            }
            Err(e) => {
                tracing::info!(job = %id, code = ?e.code(), "download failed: {e}");
                let error = JobError { code: e.code(), message: self.public_message(&e) };
                let transient = matches!(e.code(), ErrorCode::Network | ErrorCode::RateLimited);
                let still_there = self.update(&id, true, |j| {
                    let wait = RETRY_AFTER.get(j.attempt as usize).filter(|_| transient && j.state.is_active());
                    if let Some(wait) = wait {
                        j.state = JobState::Scheduled;
                        j.start_at = Some(now() + wait);
                        j.attempt += 1;
                    } else {
                        j.state = JobState::Failed;
                        j.finished_at = Some(now());
                    }
                    j.error = Some(error);
                    j.progress.speed = None;
                    j.progress.eta = None;
                    j.progress.step = None;
                });
                match still_there {
                    None => self.clean_work(&id).await,
                    Some(j) if j.state == JobState::Failed => {
                        if let Some(b) = &j.batch {
                            self.complete(&j.owner, b).await;
                        }
                    }
                    Some(_) => {}
                }
            }
        }
    }

    /// Error text safe to show, without server paths or URLs with tokens.
    pub fn public_message(&self, e: &Error) -> String {
        match e {
            Error::Http(h) => {
                tracing::debug!("{h:?}");
                if h.is_timeout() { "The site took too long to answer".into() } else { "The site could not be reached".into() }
            }
            Error::Io(_) | Error::Db(_) | Error::Json(_) if self.0.hosted.is_some() => {
                tracing::error!("{e}");
                "Something went wrong on the server".into()
            }
            e => e.to_string(),
        }
    }

    async fn perform(&self, job: &Job, cancel: &CancellationToken) -> Result<(Vec<OutputFile>, Option<String>)> {
        let work = self.work_dir(&job.id);
        // Raw downloads survive an interrupted conversion; finished files are rebuilt.
        let raw = work.join("out");
        let out = work.join("final");
        let _ = tokio::fs::remove_dir_all(&out).await;
        tokio::fs::create_dir_all(&out).await?;
        tokio::fs::create_dir_all(&raw).await?;
        let mut finished = Finished::default();

        let mut last = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
        let mut report = |p: Progress, processing: bool| {
            let step = p.step.is_some();
            if !step && last.elapsed() < Duration::from_millis(200) {
                return;
            }
            last = Instant::now();
            self.update(&job.id, false, |j| {
                if j.state.is_active() {
                    j.state = if processing { JobState::Processing } else { JobState::Running };
                    j.progress = p;
                }
            });
        };

        if let Some(input) = &job.input {
            finished = self.convert_local(job, input, &out, &work, cancel, &mut report).await?;
        } else if job.options.output == Output::File {
            let clients = self.clients();
            let url = Url::parse(&job.url).map_err(|_| Error::invalid("That link is broken"))?;
            let mut probe = tokio::select! {
                () = cancel.cancelled() => return Err(Error::Canceled),
                p = direct::probe(&clients.file, &url, job.referer.as_deref()) => p?,
            };
            if let Some(n) = job.options.filename.as_deref().filter(|n| !n.trim().is_empty()) {
                let ext = Path::new(&probe.name).extension().map(|e| e.to_string_lossy().into_owned());
                probe.name = match ext {
                    Some(e) if Path::new(n).extension().is_none_or(|x| !x.eq_ignore_ascii_case(&e)) => {
                        format!("{}.{e}", safe_name(n))
                    }
                    _ => safe_file_name(n),
                };
            }
            let task = direct::Task {
                client: clients.file,
                probe,
                referer: job.referer.clone(),
                dir: &work,
                connections: self.settings().connections,
                max_size: self.0.hosted.as_ref().map(|h| h.max_file),
                limiter: self.0.limiter.clone(),
                cancel: cancel.clone(),
            };
            // After "Save anyway" the file is already here; it is not fetched twice.
            let ready = work.join(&task.probe.name);
            let have = tokio::fs::metadata(&ready).await.map(|m| m.len()).ok();
            let whole = task.probe.size.is_some_and(|n| have == Some(n));
            let path = if whole { ready } else { direct::download(task, |p| report(p, false)).await? };
            let safety = self.check_file(job, &path, &url, cancel, &mut report).await?;
            let target = out.join(path.file_name().unwrap_or_default());
            tokio::fs::rename(&path, &target).await?;
            safety::mark_downloaded(&target, url.as_str()).await;
            self.update(&job.id, false, |j| j.safety = Some(safety));
        } else {
            tokio::select! {
                () = cancel.cancelled() => return Err(Error::Canceled),
                () = self.ready() => {}
            }
            let expected = self.fetch(job, &raw, &work, cancel, &mut report).await?;
            finished = self.finish(job, &raw, &out, &work, expected, cancel, &mut report).await?;
        }
        if cancel.is_cancelled() {
            return Err(Error::Canceled);
        }
        let files = self.deliver(job, &out, &finished).await?;
        Ok((files, finished.note))
    }

    /// Looks at a downloaded file (docs/SAFETY.md). A dangerous one stays in the work folder
    /// until the person chooses "Save anyway".
    async fn check_file(
        &self,
        job: &Job,
        path: &Path,
        url: &Url,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Progress, bool) + Send),
    ) -> Result<safety::Safety> {
        report(Progress { step: Some("Checking the file".into()), ..Progress::default() }, true);
        let (file, name, https) =
            (path.to_path_buf(), path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), url.scheme() == "https");
        let mut s = tokio::task::spawn_blocking(move || safety::inspect(&file, &name, https))
            .await
            .map_err(|e| Error::download(ErrorCode::Unknown, e.to_string()))??;
        let found = tokio::select! {
            () = cancel.cancelled() => return Err(Error::Canceled),
            f = safety::scan(path) => f,
        };
        if let Some(threat) = found {
            safety::threat(&mut s, &threat);
        }
        // Some virus scanners take a file away as soon as it is written.
        if !path.exists() {
            s.reasons.insert(0, "Your virus protection removed it as soon as it arrived.".into());
            s.level = safety::Level::Danger;
            self.update(&job.id, false, |j| j.safety = Some(s.clone()));
            return Err(Error::download(ErrorCode::Dangerous, "Not saved: your virus protection removed it as soon as it arrived."));
        }
        if s.level == safety::Level::Danger && !job.options.keep_risky {
            let why = s.reasons.first().cloned().unwrap_or_default();
            self.update(&job.id, false, |j| j.safety = Some(s.clone()));
            return Err(Error::download(ErrorCode::Dangerous, format!("Not saved: {why}")));
        }
        Ok(s)
    }

    /// Gets the media, trying other ways when the first does not work.
    async fn fetch(
        &self,
        job: &Job,
        raw: &Path,
        work: &Path,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Progress, bool) + Send),
    ) -> Result<Option<f64>> {
        let marker = work.join("fetched");
        if let Ok(text) = tokio::fs::read_to_string(&marker).await {
            return Ok(text.trim().parse().ok()); // only finishing was interrupted
        }
        // One run per part: in a single run they would all get the same name.
        let parts: Vec<Vec<Clip>> =
            if job.options.clips.len() > 1 { job.options.clips.iter().map(|c| vec![c.clone()]).collect() } else { vec![job.options.clips.clone()] };
        let count = parts.len();
        let mut expected = None;
        for (i, clips) in parts.into_iter().enumerate() {
            let name = job.options.clips.get(i).and_then(|c| c.name.as_deref());
            let suffix = part_suffix(i, count, name, self.settings().number_parts);
            if count > 1 && files_in(raw).await?.iter().any(|f| stem_of(f).ends_with(&suffix)) {
                continue; // saved before the job was paused
            }
            let cutting =
                (!clips.is_empty()).then(|| if count > 1 { format!("Cutting part {} of {count}", i + 1) } else { "Cutting the part".into() });
            let options = Options { clips, ..job.options.clone() };
            let (mut fallback, mut generic) = (0, false);
            loop {
                let env =
                    ytdlp::Env { suffix: suffix.clone(), fallback, info: self.recall(&job.url).await, referer: job.referer.clone(), ..self.env() };
                let env = ytdlp::Env { generic, ..env };
                let stop = cancel.child_token();
                write(&self.0.stops).insert(job.id.clone(), stop.clone());
                let step = if fallback > 0 { Some("Trying another way".to_string()) } else { cutting.clone() };
                if step.is_some() {
                    report(Progress { step, ..Progress::default() }, false);
                }
                match ytdlp::download(&self.0.tools, &env, &job.url, &options, work, &stop, &mut *report).await {
                    Ok(duration) => {
                        expected = duration;
                        break;
                    }
                    // The recording was ended on purpose.
                    Err(Error::Canceled) if !cancel.is_cancelled() => {
                        keep_parts(&work.join("tmp"), raw).await?;
                        tokio::fs::write(work.join("cut-off"), "").await?;
                        break;
                    }
                    Err(e) => {
                        let tries = match e.code() {
                            ErrorCode::Unknown | ErrorCode::Network | ErrorCode::Unavailable | ErrorCode::Unsupported => 2,
                            ErrorCode::LoginRequired => 1,
                            _ => 0,
                        };
                        if !matches!(e, Error::Canceled) && fallback >= tries && !generic && reader_is_broken(&e) {
                            tracing::info!(job = %job.id, "trying the universal reader");
                            (generic, fallback) = (true, 0);
                            continue;
                        }
                        if matches!(e, Error::Canceled) || fallback >= tries {
                            let whole = job.options.clips.is_empty() && !matches!(job.options.output, Output::Gif { .. });
                            if whole && !matches!(e, Error::Canceled) && self.fetch_plain(job, raw, work, cancel, &mut *report).await {
                                break;
                            }
                            return Err(e);
                        }
                        tracing::info!(job = %job.id, "way {} failed: {e}", fallback + 1);
                        fallback += 1;
                    }
                }
            }
        }
        let whole = job.options.clips.is_empty() && !job.options.skip_sponsors && !matches!(job.options.output, Output::Gif { .. });
        let expected = expected.filter(|_| whole);
        tokio::fs::write(&marker, expected.map(|d| d.to_string()).unwrap_or_default()).await?;
        Ok(expected)
    }

    /// The last way: if the address simply is a media file, take it as it is.
    async fn fetch_plain(
        &self,
        job: &Job,
        raw: &Path,
        work: &Path,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Progress, bool) + Send),
    ) -> bool {
        let clients = self.clients();
        let Ok(url) = Url::parse(&job.url) else { return false };
        let Ok(probe) = direct::probe(&clients.file, &url, job.referer.as_deref()).await else { return false };
        let media = probe.mime.as_deref().is_some_and(|m| m.starts_with("video/") || m.starts_with("audio/"));
        if !media || probe.is_manifest() {
            return false;
        }
        tracing::info!(job = %job.id, "taking it as a plain file");
        let task = direct::Task {
            client: clients.file,
            probe,
            referer: job.referer.clone(),
            dir: work,
            connections: self.settings().connections,
            max_size: self.0.hosted.as_ref().map(|h| h.max_file),
            limiter: self.0.limiter.clone(),
            cancel: cancel.clone(),
        };
        let stem = safe_name(job.options.filename.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&job.title));
        match direct::download(task, |p| report(p, false)).await {
            Ok(path) => tokio::fs::rename(&path, raw.join(format!("{stem}.media"))).await.is_ok(),
            Err(e) => {
                tracing::debug!("plain file: {e}");
                false
            }
        }
    }

    /// Turns what was fetched into what was asked for.
    #[allow(clippy::too_many_arguments)]
    async fn finish(
        &self,
        job: &Job,
        raw: &Path,
        out: &Path,
        work: &Path,
        expected: Option<f64>,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Progress, bool) + Send),
    ) -> Result<Finished> {
        let o = &job.options;
        let tags = o.tags.pairs();
        let cut_off = work.join("cut-off").is_file();
        let mut done = Finished::default();
        let mut media = Vec::new();
        let mut images = Vec::new();
        for f in files_in(raw).await? {
            match f.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase().as_str() {
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "image" => images.push(f),
                "srt" | "vtt" | "ass" | "lrc" => {
                    tokio::fs::copy(&f, out.join(f.file_name().unwrap_or_default())).await?;
                }
                _ => media.push(f),
            }
        }
        match o.output {
            Output::Gif { fps, width, repeat, webp, .. } => {
                report(Progress { step: Some("Drawing".into()), ..Progress::default() }, true);
                let clip = media.first().ok_or_else(nothing_produced)?;
                let to = out.join(format!("{}.{}", stem_of(clip), if webp { "webp" } else { "gif" }));
                convert::gif(&self.0.tools, clip, &to, None, fps, width, repeat, cancel).await?;
                return Ok(done);
            }
            Output::Image { .. } => {
                let file = media.first().ok_or_else(nothing_produced)?;
                create::pictures(&self.0.tools, file, out, stem_of(file), &o.output, cancel, &mut |p| report(p, true)).await?;
                return Ok(done);
            }
            Output::Text { timed } => {
                create::text(out, timed).await?;
                return Ok(done);
            }
            Output::Compress { .. } => {
                let max = o.max_mb.map(|mb| u64::from(mb) * 1_000_000);
                for file in &media {
                    let stem = stem_of(file).to_string();
                    if let Some(made) =
                        squeeze::compress(&self.0.tools, file, out, &stem, &o.output, max, work, cancel, &mut |p| report(p, true)).await?
                    {
                        done.about.insert(stem, made.media.about());
                        done.note = Some(made.note);
                        continue;
                    }
                    // Lean already: the video as it came, in a form that plays everywhere.
                    let request = convert::Request { work: Some(work.to_path_buf()), ..convert::Request::default() };
                    let (_, made) = convert::run(&self.0.tools, file, out, &stem, &request, cancel, |p| report(p, true)).await?;
                    done.about.insert(stem, made.about());
                    done.note = Some("It was already about as small as it goes at that level, so it was saved as it came.".into());
                }
                return Ok(done);
            }
            _ => {}
        }
        let mut cover = None;
        if let Some(image) = images.first() {
            cover = convert::make_cover(&self.0.tools, image, &work.join("cover.jpg")).await;
            if o.save_thumbnail
                && let Some(c) = &cover
            {
                tokio::fs::copy(c, out.join(format!("{}.jpg", stem_of(image)))).await?;
            }
        }
        let cover = cover.filter(|_| o.embed_thumbnail);
        // Without ffmpeg the file is still worth having as it is.
        let have_ffmpeg = self.0.tools.find(Tool::Ffmpeg).is_some();
        for (n, file) in media.iter().enumerate() {
            let stem = stem_of(file).to_string();
            let info = if have_ffmpeg { Some(convert::probe(&self.0.tools, file).await?) } else { None };
            let mut output = o.output.clone();
            if let Some(m) = &info
                && m.video.is_none()
                && matches!(output, Output::Video { .. })
            {
                output = convert::audio_instead(m);
                done.note = Some("There is no picture, so the sound was saved.".into());
            }
            if let (Some(m), Some(want)) = (&info, expected)
                && n == 0
                && m.duration > 0.0
                && m.duration < want * 0.9 - 2.0
            {
                done.note = Some(format!("The site only offers {} of {}.", clock(m.duration), clock(want)));
            }
            let untouched = matches!(output, Output::Video { container: Container::Original, .. })
                && !o.normalize
                && o.max_mb.is_none()
                && tags.is_empty()
                && !cut_off
                && o.edit == Edit::default();
            if info.is_none() || untouched {
                move_file(file, &out.join(file.file_name().unwrap_or_default())).await?;
                if let Some(m) = info {
                    done.about.insert(stem, m.about());
                }
                continue;
            }
            let pieces = match &info {
                Some(m) if o.split_every > 0 && o.clips.is_empty() => every(m.duration, o.split_every),
                _ => vec![None],
            };
            if pieces.len() > 1 {
                for (i, clip) in pieces.iter().enumerate() {
                    let stem = format!("{stem}{}", part_suffix(i, pieces.len(), None, true));
                    let request = convert::Request { clip: clip.clone(), ..self.request(o, output.clone(), file, work).await };
                    let (_, made) = convert::run(&self.0.tools, file, out, &stem, &request, cancel, |p| report(p, true)).await?;
                    done.about.insert(stem, made.about());
                }
                continue;
            }
            let request = convert::Request {
                output,
                clip: None,
                cover: cover.clone(),
                normalize: o.normalize,
                max_bytes: o.max_mb.map(|mb| u64::from(mb) * 1_000_000),
                tags: tags.clone(),
                drop_language: o.audio_language.is_some(),
                cut_off,
                burn: self.subtitles_to_burn(o, file, work).await,
                edit: o.edit.clone(),
                work: Some(work.to_path_buf()),
                ..convert::Request::default()
            };
            let (_, made) = convert::run(&self.0.tools, file, out, &stem, &request, cancel, |p| report(p, true)).await?;
            if made.audio.is_none() && made.video.is_some() && done.note.is_none() && !o.edit.mute {
                done.note = Some("This one has no sound on the site.".into());
            }
            done.about.insert(stem, made.about());
        }
        Ok(done)
    }

    async fn request(&self, o: &Options, output: Output, input: &Path, work: &Path) -> convert::Request {
        convert::Request {
            output,
            normalize: o.normalize,
            max_bytes: o.max_mb.map(|mb| u64::from(mb) * 1_000_000),
            tags: o.tags.pairs(),
            burn: self.subtitles_to_burn(o, input, work).await,
            edit: o.edit.clone(),
            work: Some(work.to_path_buf()),
            ..convert::Request::default()
        }
    }

    async fn subtitles_to_burn(&self, o: &Options, input: &Path, work: &Path) -> Option<PathBuf> {
        if !o.edit.burn_subtitles || !matches!(o.output, Output::Video { .. }) {
            return None;
        }
        convert::take_subtitles(&self.0.tools, input, &work.join("burn.srt")).await
    }

    /// Converts a file that is already on this computer.
    async fn convert_local(
        &self,
        job: &Job,
        input: &Path,
        out: &Path,
        work: &Path,
        cancel: &CancellationToken,
        report: &mut (impl FnMut(Progress, bool) + Send),
    ) -> Result<Finished> {
        let o = &job.options;
        let mut done = Finished::default();
        let stem = match o.filename.as_deref().filter(|n| !n.trim().is_empty()) {
            Some(n) => safe_name(n),
            None => safe_name(&input.file_stem().unwrap_or_default().to_string_lossy()),
        };
        let tools = &self.0.tools;
        let all: Vec<PathBuf> = std::iter::once(input.to_path_buf()).chain(job.more.iter().cloned()).collect();
        let stills = all.iter().filter(|p| create::still_kind(p).is_some()).count();
        if o.output == Output::Pdf {
            create::pdf(tools, &all, &out.join(format!("{stem}.pdf")), work, cancel, &mut |p| report(p, true)).await?;
            return Ok(done);
        }
        if stills > 0 && matches!(o.output, Output::Image { .. }) {
            for (i, p) in all.iter().enumerate() {
                let stem = if all.len() > 1 { format!("{stem}{}", part_suffix(i, all.len(), None, true)) } else { stem.clone() };
                create::pictures(tools, p, out, &stem, &o.output, cancel, &mut |p| report(p, true)).await?;
            }
            return Ok(done);
        }
        let joined;
        let input = if stills > 0 {
            joined = work.join("show.mkv");
            create::show(tools, &all, &joined, cancel, &mut |p| report(p, true)).await?;
            &joined
        } else if job.more.is_empty() {
            input
        } else {
            joined = work.join("joined.mkv");
            let sound = matches!(o.output, Output::Audio { .. });
            convert::join(tools, &all, sound, &joined, work, cancel, |p| report(p, true)).await?;
            &joined
        };
        match &o.output {
            Output::Gif { start, end, fps, width, repeat, webp } => {
                report(Progress { step: Some("Drawing".into()), ..Progress::default() }, true);
                let clip = Some(Clip { start: *start, end: *end, name: None });
                let to = out.join(format!("{stem}.{}", if *webp { "webp" } else { "gif" }));
                convert::gif(tools, input, &to, clip, *fps, *width, *repeat, cancel).await?;
                return Ok(done);
            }
            Output::Image { .. } => {
                create::pictures(tools, input, out, &stem, &o.output, cancel, &mut |p| report(p, true)).await?;
                return Ok(done);
            }
            Output::Text { timed } => {
                let found = convert::take_subtitles(tools, input, &out.join(format!("{stem}.srt"))).await;
                found.ok_or_else(|| Error::invalid("That file has no subtitles to take out"))?;
                create::text(out, *timed).await?;
                return Ok(done);
            }
            Output::Compress { .. } => {
                let max = o.max_mb.map(|mb| u64::from(mb) * 1_000_000);
                let made = squeeze::compress(tools, input, out, &stem, &o.output, max, work, cancel, &mut |p| report(p, true)).await?;
                let made = made.ok_or_else(|| Error::download(ErrorCode::Unsupported, squeeze::LEAN))?;
                done.about.insert(stem, made.media.about());
                done.note = Some(made.note);
                return Ok(done);
            }
            _ => {}
        }
        let media = convert::probe(tools, input).await?;
        let cover = match media.cover {
            Some(i) => convert::take_cover(tools, input, i, &work.join("cover.jpg")).await,
            None => None,
        };
        let clips: Vec<Option<Clip>> = if !o.clips.is_empty() {
            o.clips.iter().cloned().map(Some).collect()
        } else if o.split_every > 0 {
            every(media.duration, o.split_every)
        } else {
            vec![None]
        };
        let count = clips.len();
        for (i, clip) in clips.into_iter().enumerate() {
            let name = clip.as_ref().and_then(|c| c.name.as_deref());
            let stem = format!("{stem}{}", part_suffix(i, count, name, self.settings().number_parts));
            let request = convert::Request { clip, cover: cover.clone(), ..self.request(o, o.output.clone(), input, work).await };
            let (_, made) = convert::run(tools, input, out, &stem, &request, cancel, |p| report(p, true)).await?;
            done.about.insert(stem, made.about());
        }
        Ok(done)
    }

    // ---- files people send ---------------------------------------------------

    fn upload_dir(&self, owner: &str) -> PathBuf {
        self.0.data.join("uploads").join(safe_name(owner))
    }

    /// Where a new upload goes, after checking there is room for one.
    pub async fn new_upload(&self, owner: &str, name: &str) -> Result<(String, PathBuf, Option<u64>)> {
        let dir = self.upload_dir(owner);
        tokio::fs::create_dir_all(&dir).await?;
        if files_in(&dir).await?.len() >= 60 {
            return Err(Error::Limit("There are too many files waiting. Convert or remove some first.".into()));
        }
        let mut limit = None;
        if let Some(h) = &self.0.hosted {
            let used = ytdlp::size_of_all(&self.0.data.join("uploads")).await;
            let saved: u64 = read(&self.0.jobs).values().flat_map(|j| &j.files).map(|f| f.size).sum();
            if used + saved >= h.disk_quota {
                return Err(Error::Limit("The server is full right now. Try again a little later.".into()));
            }
            limit = Some(h.max_file);
        }
        let ext = Path::new(name).extension().map(|e| safe_name(&e.to_string_lossy())).filter(|e| e.len() <= 8).unwrap_or_else(|| "bin".into());
        let id = format!("{}.{ext}", uuid::Uuid::new_v4().simple());
        let path = dir.join(&id);
        Ok((id, path, limit))
    }

    /// The path of an upload. Ids are ours, so anything else is refused.
    pub fn upload(&self, owner: &str, id: &str) -> Result<PathBuf> {
        let fine = id.len() <= 48 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') && !id.starts_with('.') && !id.contains("..");
        Some(self.upload_dir(owner).join(id)).filter(|p| fine && p.is_file()).ok_or(Error::NotFound)
    }

    pub async fn inspect_upload(&self, owner: &str, id: &str) -> Result<convert::Media> {
        convert::probe(&self.0.tools, &self.upload(owner, id)?).await
    }

    pub async fn drop_upload(&self, owner: &str, id: &str) -> Result<()> {
        Ok(tokio::fs::remove_file(self.upload(owner, id)?).await?)
    }

    /// Sent files have done their work once the result is there.
    async fn drop_uploads_of(&self, job: &Job) {
        let home = self.0.data.join("uploads");
        for p in job.input.iter().chain(&job.more).filter(|p| p.starts_with(&home)) {
            let _ = tokio::fs::remove_file(p).await;
        }
    }

    // ---- following channels and playlists -------------------------------------

    pub fn follows(&self) -> Vec<Follow> {
        read(&self.0.follows).iter().map(|f| Follow { seen: Vec::new(), ..f.clone() }).collect()
    }

    fn announce_follows(&self) {
        let _ = self.0.events.send(Event::Follows { follows: self.follows() });
    }

    pub async fn follow(&self, n: NewFollow) -> Result<Vec<Follow>> {
        if self.0.hosted.is_some() {
            return Err(Error::invalid("Following works in the app on your own computer"));
        }
        if !(1..=720).contains(&n.hours) || n.latest > 50 {
            return Err(Error::invalid("Look every 1 to 720 hours, and get up to 50 that are already there"));
        }
        if read(&self.0.follows).len() >= 200 {
            return Err(Error::Limit("You can follow 200 channels and playlists".into()));
        }
        let url = videos_of(&parse_link(&n.url).ok_or_else(|| Error::invalid("That is not a link"))?);
        if read(&self.0.follows).iter().any(|f| f.url == url) {
            return Err(Error::invalid("You already follow this"));
        }
        n.options.edit.validate()?;
        ytdlp::job_args(&n.options, &ytdlp::Env::default())?;
        let found = self.entries_of(&url).await?;
        let mut f = Follow {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title: n.title.chars().take(200).collect(),
            url,
            options: Options { group: Some(n.title.chars().take(200).collect()), index: None, clips: Vec::new(), filename: None, ..n.options },
            hours: n.hours,
            paused: false,
            checked_at: now(),
            last_error: None,
            found: 0,
            seen: found.iter().skip(n.latest).map(|e| e.url.clone()).collect(),
            only: n.only,
        };
        self.add_new(&mut f, &found)?;
        self.0.store.save_follow(&f)?;
        write(&self.0.follows).push(f);
        self.announce_follows();
        Ok(self.follows())
    }

    async fn entries_of(&self, url: &str) -> Result<Vec<crate::model::Entry>> {
        self.ready().await;
        match ytdlp::resolve(&self.0.tools, &self.env(), url, CollectionSource::Playlist).await?.0 {
            Resolved::Collection(c) => Ok(c.entries),
            _ => Err(Error::invalid("Only channels and playlists can be followed")),
        }
    }

    /// Queues what has not been seen yet, oldest first.
    fn add_new(&self, f: &mut Follow, found: &[crate::model::Entry]) -> Result<usize> {
        let fresh: Vec<_> = found.iter().filter(|e| !f.seen.contains(&e.url)).take(50).collect();
        let jobs: Vec<NewJob> = fresh
            .iter()
            .rev()
            .filter(|e| f.only.wants(e))
            .map(|e| NewJob {
                thumbnail: e.thumbnail.clone(),
                ..NewJob::link(&e.url, Some(e.title.clone()), Options { item: e.item, ..f.options.clone() })
            })
            .collect();
        let n = jobs.len();
        if n > 0 {
            self.add(LOCAL_OWNER, jobs)?;
        }
        f.seen.extend(fresh.iter().map(|e| e.url.clone()));
        f.found += u32::try_from(n).unwrap_or(0);
        Ok(n)
    }

    /// Looks for new ones now.
    pub async fn check_follow(&self, id: &str) -> Result<usize> {
        let _turn = self.0.looking.lock().await;
        let mut f = read(&self.0.follows).iter().find(|f| f.id == id).cloned().ok_or(Error::NotFound)?;
        let result = match self.entries_of(&f.url).await {
            Ok(found) => {
                let n = self.add_new(&mut f, &found);
                // Enough to recognise what the site still lists.
                let extra = f.seen.len().saturating_sub(5000);
                f.seen.drain(..extra);
                n
            }
            Err(e) => Err(e),
        };
        f.checked_at = now();
        f.last_error = result.as_ref().err().map(|e| self.public_message(e));
        let saved = {
            let mut all = write(&self.0.follows);
            all.iter_mut().find(|x| x.id == id).map(|x| {
                f.paused = x.paused;
                *x = f.clone();
            })
        };
        if saved.is_some() {
            self.0.store.save_follow(&f)?;
            self.announce_follows();
        }
        result
    }

    pub fn pause_follow(&self, id: &str, paused: bool) -> Result<Vec<Follow>> {
        let f = {
            let mut all = write(&self.0.follows);
            let f = all.iter_mut().find(|f| f.id == id).ok_or(Error::NotFound)?;
            f.paused = paused;
            f.clone()
        };
        self.0.store.save_follow(&f)?;
        self.announce_follows();
        Ok(self.follows())
    }

    pub fn unfollow(&self, id: &str) -> Result<Vec<Follow>> {
        write(&self.0.follows).retain(|f| f.id != id);
        self.0.store.delete_follow(id)?;
        self.announce_follows();
        Ok(self.follows())
    }

    async fn keep_following(self) {
        loop {
            tokio::select! {
                () = self.0.shutdown.cancelled() => return,
                () = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
            let due: Vec<String> = read(&self.0.follows)
                .iter()
                .filter(|f| !f.paused && now() - f.checked_at >= i64::from(f.hours) * 3600)
                .map(|f| f.id.clone())
                .collect();
            for id in due {
                if let Err(e) = self.check_follow(&id).await {
                    tracing::info!("looking for new ones failed: {e}");
                }
            }
        }
    }

    /// Moves finished files to where the user wants them.
    async fn deliver(&self, job: &Job, out: &Path, finished: &Finished) -> Result<Vec<OutputFile>> {
        let s = self.settings();
        let root = if self.0.hosted.is_some() { s.download_dir.join(&job.id) } else { s.download_dir.clone() };
        let found = files_in(out).await?;
        let mut sized = Vec::new();
        for f in &found {
            sized.push((tokio::fs::metadata(f).await?.len(), f));
        }
        let main = sized.iter().max_by_key(|(n, _)| *n).map(|(_, f)| f.as_path());
        let mut dir = target_dir(&root, &job.options)?;
        // Servers for others keep one flat folder per job.
        if self.0.hosted.is_none() {
            if s.format_folders
                && let Some(ext) = main.and_then(Path::extension)
            {
                dir.push(safe_name(&ext.to_string_lossy().to_uppercase()));
            }
            let parts = job.options.clips.len() > 1 || job.options.split_chapters;
            if s.part_folders && parts && found.len() > 1 {
                dir.push(safe_name(job.options.filename.as_deref().unwrap_or(&job.title)));
            }
        }
        tokio::fs::create_dir_all(&dir).await?;
        let mut files = Vec::new();
        for from in found {
            let mut name = safe_file_name(&from.file_name().unwrap_or_default().to_string_lossy());
            let is_media = matches!(sniff::kind_of(&name), Some(EntryKind::Video | EntryKind::Audio));
            let about = finished.about.get(stem_of(&from)).cloned().or_else(|| finished.only().filter(|_| is_media));
            if s.quality_in_name && is_media {
                name = with_quality(&name, about.as_deref());
            }
            let size = tokio::fs::metadata(&from).await?.len();
            let to = claim_path(&dir, &name)?;
            if let Err(e) = move_file(&from, &to).await {
                let _ = tokio::fs::remove_file(&to).await;
                return Err(e.into());
            }
            files.push(OutputFile { name: to.file_name().unwrap_or_default().to_string_lossy().into_owned(), size, about, path: Some(to) });
        }
        if files.is_empty() {
            return Err(nothing_produced());
        }
        files.sort_by_key(|f| std::cmp::Reverse(f.size));
        Ok(files)
    }
}

/// What `finish` found out along the way.
#[derive(Default)]
struct Finished {
    note: Option<String>,
    about: HashMap<String, String>,
}

impl Finished {
    /// For files whose name changed on delivery, when there is no doubt which one it is.
    fn only(&self) -> Option<String> {
        (self.about.len() == 1).then(|| self.about.values().next().cloned()).flatten()
    }
}

/// Parts of so many minutes each. A last one of a few seconds joins the one before.
fn every(duration: f64, minutes: u32) -> Vec<Option<Clip>> {
    let step = f64::from(minutes.max(1)) * 60.0;
    let n = ((duration - 5.0).max(0.1) / step).ceil().clamp(1.0, 500.0) as u32;
    if n == 1 {
        return vec![None];
    }
    (0..n).map(|i| Some(Clip { start: f64::from(i) * step, end: if i + 1 == n { duration } else { f64::from(i + 1) * step }, name: None })).collect()
}

/// Tells the parts of one video apart.
fn part_suffix(i: usize, count: usize, name: Option<&str>, number: bool) -> String {
    let name: String = name.map(safe_name).unwrap_or_default().chars().take(60).collect();
    let name = name.trim();
    match (count > 1, name.is_empty()) {
        (false, true) => String::new(),
        (false, false) => format!(" - {name}"),
        (true, true) => format!(" {:02}", i + 1),
        (true, false) if number => format!(" - {:02} {name}", i + 1),
        // Two parts may share a name, and then one would replace the other.
        (true, false) => format!(" - {name} {:02}", i + 1),
    }
}

/// "Title.mp4" of a "1080p H.264 AAC" file becomes "Title [1080p].mp4".
fn with_quality(name: &str, about: Option<&str>) -> String {
    let Some(q) = about.and_then(|a| a.split(' ').next()).filter(|q| q.ends_with('p') && q[..q.len() - 1].parse::<u32>().is_ok()) else {
        return name.to_string();
    };
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem} [{q}].{ext}"),
        None => format!("{name} [{q}]"),
    }
}

/// The cookie file format every downloader reads.
fn netscape(cookies: &[Cookie]) -> String {
    let mut s = String::from("# Netscape HTTP Cookie File\n");
    let clean = |t: &str| !t.contains(['\t', '\n', '\r']);
    for c in cookies.iter().filter(|c| clean(&c.name) && clean(&c.value) && clean(&c.path) && clean(&c.domain) && !c.domain.is_empty()) {
        let yes = |b: bool| if b { "TRUE" } else { "FALSE" };
        let (domain, path) = (&c.domain, if c.path.is_empty() { "/" } else { &c.path });
        let expires = c.expires.unwrap_or(0).max(0);
        s.push_str(&format!("{domain}\t{}\t{path}\t{}\t{expires}\t{}\t{}\n", yes(domain.starts_with('.')), yes(c.secure), c.name, c.value));
    }
    s
}

pub(crate) fn stem_of(p: &Path) -> &str {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("media")
}

pub(crate) fn clock(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Two processes working on the same queue would download everything twice.
async fn lock(data: &Path) -> Result<std::fs::File> {
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("lock"))?;
    for _ in 0..20 {
        if file.try_lock().is_ok() {
            return Ok(file);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(Error::invalid("One for All is already running with this data folder. Close the other window or server first."))
}

/// The site answered, but what reads it did not understand the answer.
/// Links that name a file that is neither video nor sound, such as `report.pdf`.
fn plainly_a_file(url: &Url) -> bool {
    #[rustfmt::skip]
    const FILES: &[&str] = &[
        "pdf", "zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst", "exe", "msi", "dmg", "pkg", "apk", "aab", "ipa", "deb", "rpm",
        "appimage", "iso", "img", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "txt", "csv", "json", "xml", "epub", "jpg",
        "jpeg", "png", "gif", "webp", "heic", "svg", "torrent", "jar", "ttf", "otf",
    ];
    let name = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or("").to_ascii_lowercase();
    name.rsplit_once('.').is_some_and(|(_, ext)| FILES.contains(&ext))
}

fn reader_is_broken(e: &Error) -> bool {
    matches!(e.code(), ErrorCode::Unknown | ErrorCode::Unsupported) && !e.to_string().starts_with("No known player")
}

/// A channel's front page lists its tabs; its videos are what people mean.
fn videos_of(url: &Url) -> String {
    let path = url.path().trim_end_matches('/');
    let youtube = url.host_str().is_some_and(|h| h.trim_start_matches("www.").trim_start_matches("m.") == "youtube.com");
    let parts = path.split('/').filter(|p| !p.is_empty()).count();
    let front = (path.starts_with("/@") && parts == 1) || (["/channel/", "/c/", "/user/"].iter().any(|p| path.starts_with(p)) && parts == 2);
    if youtube && front { format!("https://www.youtube.com{path}/videos") } else { url.to_string() }
}

async fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(mut entries) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = entries.next_entry().await {
            if e.file_type().await.is_ok_and(|t| t.is_dir()) {
                found.push(e.path());
            }
        }
    }
    found
}

fn needs_another_door(e: &Error) -> bool {
    matches!(e.code(), ErrorCode::LoginRequired | ErrorCode::Unknown | ErrorCode::Unsupported | ErrorCode::Unavailable)
}

/// The public player some sites offer for embedding, which also answers people
/// without an account. Videos whose owners do not allow embedding stay closed.
fn other_door(url: &Url) -> Option<String> {
    let host = url.host_str()?.trim_start_matches("www.");
    if host != "vimeo.com" {
        return None;
    }
    let parts: Vec<&str> = url.path_segments()?.collect();
    let i = parts.iter().position(|p| p.len() >= 6 && p.bytes().all(|b| b.is_ascii_digit()))?;
    // The second part is the key to an unlisted video.
    let key = parts.get(i + 1).filter(|k| k.len() >= 8 && k.bytes().all(|b| b.is_ascii_hexdigit()));
    Some(format!("https://player.vimeo.com/video/{}{}", parts[i], key.map(|k| format!("?h={k}")).unwrap_or_default()))
}

/// Takes over what a live stream left behind. It is written so that every byte
/// up to the end is playable.
async fn keep_parts(tmp: &Path, raw: &Path) -> Result<()> {
    for f in files_in(tmp).await? {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(name) = name.strip_suffix(".part")
            && tokio::fs::metadata(&f).await?.len() > 0
        {
            tokio::fs::rename(&f, raw.join(name)).await?;
        }
    }
    if files_in(raw).await?.is_empty() { Err(nothing_produced()) } else { Ok(()) }
}

fn nothing_produced() -> Error {
    Error::download(ErrorCode::Unknown, "The site answered, but there was nothing to save")
}

pub(crate) async fn files_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(e) = entries.next_entry().await? {
        if e.file_type().await?.is_file() {
            found.push(e.path());
        }
    }
    found.sort();
    Ok(found)
}

fn target_dir(root: &Path, o: &Options) -> Result<PathBuf> {
    let mut dir = match o.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) if Path::new(f).is_absolute() => PathBuf::from(f),
        Some(f) if Path::new(f).components().all(|c| matches!(c, Component::Normal(_))) => root.join(f),
        Some(_) => {
            return Err(Error::invalid("The folder must be a full path or a name inside the download folder"));
        }
        None => root.to_path_buf(),
    };
    if let Some(g) = o.group.as_deref().filter(|g| !g.trim().is_empty()) {
        dir.push(safe_name(g));
    }
    Ok(dir)
}

/// Reads what people paste: full links, links without a scheme, or nothing link-like.
pub fn parse_link(input: &str) -> Option<Url> {
    let s = input.trim();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    if let Ok(u) = Url::parse(s) {
        if matches!(u.scheme(), "http" | "https") {
            return u.has_host().then_some(u);
        }
        // "example.com:8080/x" parses with scheme "example.com".
        if s.contains("://") || !u.scheme().contains('.') {
            return None;
        }
    }
    let host = s.split(['/', '?', '#', ':']).next()?;
    let tld = host.rsplit_once('.')?.1;
    let plausible = tld.len() >= 2 && tld.chars().all(|c| c.is_alphabetic());
    plausible.then(|| Url::parse(&format!("https://{s}")).ok()).flatten()
}

/// Which engine fetches an entry found on a page.
pub fn output_for(kind: EntryKind) -> Output {
    if kind.is_file() { Output::File } else { Output::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_document_is_not_passed_off_as_a_video() {
        let is = |u: &str| plainly_a_file(&Url::parse(u).unwrap());
        assert!(is("https://a.org/files/Report.PDF"));
        assert!(is("https://a.org/setup.exe?x=1"));
        assert!(!is("https://a.org/clip.mp4"));
        assert!(!is("https://a.org/watch?v=1"));
        assert!(!is("https://a.org/"));
    }

    #[test]
    fn links_and_searches() {
        for (s, want) in [
            ("https://a.com/x", Some("https://a.com/x")),
            ("  youtu.be/abc ", Some("https://youtu.be/abc")),
            ("example.com:8080/x", Some("https://example.com:8080/x")),
            ("lofi beats", None),
            ("lofi", None),
            ("file:///etc/passwd", None),
            ("javascript:alert(1)", None),
            ("ftp://a.com/x", None),
            ("v1.0", None),
            ("", None),
        ] {
            assert_eq!(parse_link(s).map(String::from).as_deref(), want, "{s:?}");
        }
    }

    #[test]
    fn other_doors() {
        let door = |u: &str| other_door(&Url::parse(u).unwrap());
        assert_eq!(door("https://vimeo.com/1235251718").as_deref(), Some("https://player.vimeo.com/video/1235251718"));
        assert_eq!(door("https://vimeo.com/channels/staffpicks/1235251718").as_deref(), Some("https://player.vimeo.com/video/1235251718"));
        assert_eq!(door("https://vimeo.com/1235251718/ab12cd34ef").as_deref(), Some("https://player.vimeo.com/video/1235251718?h=ab12cd34ef"));
        assert_eq!(door("https://vimeo.com/about"), None);
        assert_eq!(door("https://example.com/1235251718"), None);
    }

    #[test]
    fn pieces_cover_everything() {
        assert_eq!(every(100.0, 2), vec![None]);
        assert_eq!(every(122.0, 1), every(122.0, 1));
        let p: Vec<(f64, f64)> = every(122.0, 1).into_iter().flatten().map(|c| (c.start, c.end)).collect();
        assert_eq!(p, [(0.0, 60.0), (60.0, 122.0)], "two seconds are no part of their own");
        assert_eq!(every(601.0, 5).len(), 2);
    }

    #[test]
    fn part_names() {
        assert_eq!(part_suffix(0, 1, None, true), "");
        assert_eq!(part_suffix(0, 1, Some("Intro"), true), " - Intro");
        assert_eq!(part_suffix(1, 3, None, true), " 02");
        assert_eq!(part_suffix(1, 3, Some("a/b"), true), " - 02 a_b");
        assert_ne!(part_suffix(1, 3, Some("same"), false), part_suffix(2, 3, Some("same"), false));
    }

    #[test]
    fn quality_goes_before_the_extension() {
        assert_eq!(with_quality("A.b.mp4", Some("1080p H.264 AAC")), "A.b [1080p].mp4");
        assert_eq!(with_quality("A.mp3", Some("MP3")), "A.mp3");
        assert_eq!(with_quality("A.mp4", None), "A.mp4");
    }

    #[test]
    fn cookie_file_lines_cannot_be_forged() {
        let c =
            |value: &str| Cookie { domain: ".a.com".into(), path: "/".into(), secure: true, expires: None, name: "n".into(), value: value.into() };
        let text = netscape(&[c("v"), c("x\n.bank.com\tTRUE\t/\tTRUE\t0\tsid\tevil")]);
        assert_eq!(text.lines().collect::<Vec<_>>(), ["# Netscape HTTP Cookie File", ".a.com\tTRUE\t/\tTRUE\t0\tn\tv"]);
    }

    #[test]
    fn folders_stay_inside() {
        let root = Path::new("/dl");
        let dir =
            |folder: &str, group: &str| target_dir(root, &Options { folder: Some(folder.into()), group: Some(group.into()), ..Options::default() });
        assert_eq!(dir("music", "a/../b").unwrap(), root.join("music/a_.._b"));
        assert_eq!(dir("", "").unwrap(), root);
        assert!(dir("../x", "").is_err());
        assert!(dir("a/../../x", "").is_err());
    }
}
