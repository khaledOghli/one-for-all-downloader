//! `ofa`: web server and command line for One for All.

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use ofa_core::model::{AudioFormat, Batch, Codec, Container, ImageFormat, JobState, NewJob, Options, Output, Resolved, Settings, Squeeze};
use ofa_core::service::{LOCAL_OWNER, output_for};
use ofa_core::tools::Tools;
use ofa_core::{Hosted, Service, items, paths};
use ofa_server::{api, phone};
use std::io::{IsTerminal, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "ofa", version, about = "Download video, audio, pictures and files from any website")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the web app
    Serve(Serve),
    /// Download links right here in the terminal
    Get(Get),
    /// Convert files that are already on this computer
    Convert(Convert),
    /// Show what a link leads to, as JSON
    Info {
        link: String,
        /// List everything on the page instead of its main video
        #[arg(long)]
        page: bool,
    },
    /// Check the helper programs, or install the missing ones
    Tools {
        #[arg(long)]
        install: bool,
        /// Put everything an installer ships into this folder
        #[arg(long, value_name = "DIR")]
        bundle: Option<PathBuf>,
        /// The system the installer is for, e.g. windows-x86_64
        #[arg(long, requires = "bundle")]
        target: Option<String>,
    },
}

#[derive(clap::Args)]
struct Serve {
    #[arg(long, env = "OFA_PORT", default_value_t = 4870)]
    port: u16,
    /// Let other people use this server: private queues, limits, no local settings
    #[arg(long, env = "OFA_PUBLIC")]
    public: bool,
    /// Running behind an HTTPS reverse proxy that sets X-Forwarded-For
    #[arg(long, env = "OFA_TRUST_PROXY", requires = "public")]
    trust_proxy: bool,
    /// Largest file in MB (public servers)
    #[arg(long, env = "OFA_MAX_FILE_MB", default_value_t = 2048)]
    max_file_mb: u64,
    /// Minutes to keep finished files (public servers)
    #[arg(long, env = "OFA_KEEP_MINUTES", default_value_t = 120)]
    keep_minutes: u64,
    /// Total space in GB (public servers)
    #[arg(long, env = "OFA_DISK_GB", default_value_t = 50)]
    disk_gb: u64,
    /// Let phones in this network use it too, after scanning a code
    #[arg(long, env = "OFA_PHONE", conflicts_with = "public")]
    phone: bool,
    /// Open the browser
    #[arg(long, conflicts_with = "public")]
    open: bool,
}

#[derive(clap::Args)]
struct Get {
    /// Links, or - to read them from standard input
    #[arg(required = true)]
    links: Vec<String>,
    /// Which of a playlist, e.g. 1-10,15,20- or -3 for the last three
    #[arg(long, allow_hyphen_values = true)]
    items: Option<String>,
    /// Put everything into one file afterwards, with chapters
    #[arg(long)]
    join: bool,
    /// Save what is said as text instead
    #[arg(long, conflicts_with_all = ["audio", "quality"])]
    text: bool,
    /// Wait until this time of day, e.g. 01:30
    #[arg(long, value_name = "HH:MM")]
    at: Option<String>,
    /// Smaller, while it still looks the same: light, balanced, strong or smallest
    #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "balanced", conflicts_with_all = ["audio", "small"])]
    compress: Option<Level>,
    /// With --compress: AV1, smaller still; Apple devices play it only from 2023 on
    #[arg(long, requires = "compress")]
    av1: bool,
    /// With --compress: H.264, larger but plays on devices from before 2017
    #[arg(long, requires = "compress", conflicts_with = "av1")]
    everywhere: bool,
    /// With --compress: use the graphics chip; many times faster, for phone and camera recordings
    #[arg(long, requires = "compress")]
    fast: bool,
    /// With --compress: make each file fit, in MB
    #[arg(long, requires = "compress")]
    max_mb: Option<u32>,
    /// Half the size, for devices from about 2017 on (H.265)
    #[arg(long)]
    small: bool,
    /// Save audio only, in this format
    #[arg(short, long, value_enum)]
    audio: Option<Audio>,
    /// Highest video resolution, e.g. 1080
    #[arg(short, long)]
    quality: Option<u32>,
    /// Keep the original codec, even if QuickTime or a TV cannot play it
    #[arg(long)]
    keep_codec: bool,
    /// Folder to save to
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// Download everything found on the page
    #[arg(long)]
    page: bool,
    /// Browser whose cookies unlock private media
    #[arg(long)]
    cookies_from: Option<String>,
}

#[derive(clap::Args)]
struct Convert {
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// What to make: mp4, mkv, mov, webm, avi, gif, webp, jpg, png, avif, pdf, txt, srt, or any sound format
    #[arg(short, long, conflicts_with = "audio")]
    to: Option<String>,
    /// Put the files into one
    #[arg(long)]
    join: bool,
    /// Smaller, while it still looks the same: light, balanced, strong or smallest
    #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "balanced", conflicts_with_all = ["audio", "small"])]
    compress: Option<Level>,
    /// With --compress: AV1, smaller still; Apple devices play it only from 2023 on
    #[arg(long, requires = "compress")]
    av1: bool,
    /// With --compress: H.264, larger but plays on devices from before 2017
    #[arg(long, requires = "compress", conflicts_with = "av1")]
    everywhere: bool,
    /// With --compress: use the graphics chip; many times faster, for phone and camera recordings
    #[arg(long, requires = "compress")]
    fast: bool,
    /// Half the size, for devices from about 2017 on (H.265)
    #[arg(long)]
    small: bool,
    /// Make each file fit, in MB
    #[arg(long)]
    max_mb: Option<u32>,
    /// A new file every so many minutes
    #[arg(long, value_name = "MINUTES", default_value_t = 0)]
    split: u32,
    /// Save audio only, in this format
    #[arg(short, long, value_enum)]
    audio: Option<Audio>,
    /// Highest video resolution, e.g. 1080
    #[arg(short, long)]
    quality: Option<u32>,
    /// Folder to save to
    #[arg(short, long)]
    out: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Level {
    Light,
    Balanced,
    Strong,
    Smallest,
}

/// How a file is compressed, from the flags.
fn squeeze(level: Level, av1: bool, everywhere: bool, fast: bool) -> Output {
    let level = match level {
        Level::Light => Squeeze::Light,
        Level::Balanced => Squeeze::Balanced,
        Level::Strong => Squeeze::Strong,
        Level::Smallest => Squeeze::Smallest,
    };
    Output::Compress { level, codec: if av1 { Codec::Av1 } else { Codec::Auto }, everywhere, fast }
}

#[derive(Clone, Copy, ValueEnum)]
enum Audio {
    Mp3,
    M4a,
    Opus,
    Flac,
    Wav,
    Original,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,ofa=info,ofa_core=info".into()))
        .with_writer(std::io::stderr)
        .init();
    match Cli::parse().command {
        Command::Serve(s) => serve(s).await,
        Command::Get(g) => get(g).await,
        Command::Convert(c) => convert(c).await,
        Command::Info { link, page } => info(&link, page).await,
        Command::Tools { bundle: Some(dir), target, .. } => bundle(&dir, target).await,
        Command::Tools { install, .. } => tools(install).await,
    }
}

async fn serve(s: Serve) -> anyhow::Result<()> {
    let hosted = s.public.then(|| Hosted {
        max_file: s.max_file_mb << 20,
        keep: Duration::from_secs(s.keep_minutes * 60),
        disk_quota: s.disk_gb << 30,
        ..Hosted::default()
    });
    let ip = if s.public { [0, 0, 0, 0] } else { [127, 0, 0, 1] };
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from((ip, s.port))).await.with_context(|| format!("port {} is not available", s.port))?;
    let service = Service::open(paths::data_dir(), hosted).await?;
    service.look_after_tools().await;
    let url = format!("http://localhost:{}", listener.local_addr()?.port());
    println!("One for All is running at {url}");
    if s.open
        && let Err(e) = open::that(&url)
    {
        tracing::warn!("could not open the browser: {e}");
    }
    let _door = if s.phone {
        let key = phone::Key::load(&paths::data_dir())?;
        let door = phone::open(service.clone(), key.clone(), phone::PORT).await?;
        match phone::invite(&key, door.port) {
            Some(i) => println!("On your phone, in the same network: {}", i.url),
            None => tracing::warn!("this computer is not in a private network, so phones cannot reach it"),
        }
        Some(door)
    } else {
        None
    };
    let app = api::router(service.clone(), api::Config { trust_proxy: s.trust_proxy, ..api::Config::default() });
    let server = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>());
    // Event streams never end by themselves, so waiting for them would hang.
    tokio::select! {
        r = server => r?,
        () = stop_signal() => {}
    }
    service.shutdown().await;
    Ok(())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

impl Audio {
    fn output(self) -> Output {
        let format = match self {
            Self::Mp3 => AudioFormat::Mp3,
            Self::M4a => AudioFormat::M4a,
            Self::Opus => AudioFormat::Opus,
            Self::Flac => AudioFormat::Flac,
            Self::Wav => AudioFormat::Wav,
            Self::Original => AudioFormat::Original,
        };
        Output::Audio { format, bitrate: None }
    }
}

fn video(container: Container, max_height: Option<u32>, compatible: bool, small: bool) -> Output {
    Output::Video { container, max_height, compatible, codec: if small { Codec::H265 } else { Codec::Auto } }
}

/// What a file extension stands for.
fn target(ext: &str, quality: Option<u32>, small: bool) -> anyhow::Result<Output> {
    let sound = |format| Output::Audio { format, bitrate: None };
    let picture = |format| Output::Image { format, at: 0.0, every: 0.0, sheet: false, width: 0 };
    Ok(match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "mp4" => video(Container::Mp4, quality, true, small),
        "mkv" => video(Container::Mkv, quality, true, small),
        "mov" => video(Container::Mov, quality, true, small),
        "webm" => video(Container::Webm, quality, false, false),
        "avi" => video(Container::Avi, quality, false, false),
        "gif" => Output::Gif { start: 0.0, end: 10.0, fps: 15, width: 480, repeat: true, webp: false },
        "webp" => picture(ImageFormat::Webp),
        "jpg" | "jpeg" => picture(ImageFormat::Jpg),
        "png" => picture(ImageFormat::Png),
        "avif" => picture(ImageFormat::Avif),
        "pdf" => Output::Pdf,
        "txt" => Output::Text { timed: false },
        "srt" => Output::Text { timed: true },
        "mp3" => sound(AudioFormat::Mp3),
        "m4a" => sound(AudioFormat::M4a),
        "aac" => sound(AudioFormat::Aac),
        "opus" => sound(AudioFormat::Opus),
        "flac" => sound(AudioFormat::Flac),
        "alac" => sound(AudioFormat::Alac),
        "wav" => sound(AudioFormat::Wav),
        "aiff" => sound(AudioFormat::Aiff),
        "wma" => sound(AudioFormat::Wma),
        "ogg" => sound(AudioFormat::Ogg),
        "ac3" => sound(AudioFormat::Ac3),
        "m4b" => sound(AudioFormat::M4b),
        "m4r" => sound(AudioFormat::M4r),
        other => anyhow::bail!("{other} is not a format this app makes"),
    })
}

/// Seconds until a time of day comes round.
fn seconds_until(at: &str) -> anyhow::Result<u64> {
    let want = chrono::NaiveTime::parse_from_str(at, "%H:%M").map_err(|_| anyhow::anyhow!("Write the time like this: 01:30"))?;
    let left = (want - chrono::Local::now().time()).num_seconds();
    Ok(u64::try_from(if left < 0 { left + 86_400 } else { left })?)
}

async fn convert(c: Convert) -> anyhow::Result<()> {
    let scratch = Scratch::new()?;
    let s = Service::open(scratch.0.clone(), None).await?;
    set_up(&s).await;
    let out = std::path::absolute(c.out.unwrap_or_else(|| PathBuf::from(".")))?;
    s.set_settings(Settings { download_dir: out, ..Settings::default() })?;
    let output = match (&c.to, c.compress) {
        (_, Some(l)) => squeeze(l, c.av1, c.everywhere, c.fast),
        (Some(t), None) => target(t, c.quality, c.small)?,
        (None, None) => c.audio.map_or_else(|| video(Container::Mp4, c.quality, true, c.small), Audio::output),
    };
    let options = Options { output, max_mb: c.max_mb, split_every: c.split, ..Options::default() };
    let files = c.files.iter().map(std::path::absolute).collect::<Result<Vec<_>, _>>()?;
    let one = |input: &PathBuf| NewJob { input: Some(input.clone()), ..NewJob::link("", None, options.clone()) };
    let together = c.join || options.output == Output::Pdf;
    let jobs = match files.split_first() {
        Some((first, more)) if together => vec![NewJob { more: more.to_vec(), ..one(first) }],
        _ => files.iter().map(one).collect(),
    };
    finish(&s, jobs).await
}

/// A private queue, so the command line works while the app is open.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> anyhow::Result<Self> {
        let dir = paths::data_dir().join("cli").join(format!(
            "{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis()
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn info(link: &str, page: bool) -> anyhow::Result<()> {
    let scratch = Scratch::new()?;
    let s = Service::open(scratch.0.clone(), None).await?;
    set_up(&s).await;
    println!("{}", serde_json::to_string_pretty(&s.resolve(link, page, None).await?)?);
    Ok(())
}

async fn get(g: Get) -> anyhow::Result<()> {
    let scratch = Scratch::new()?;
    let s = Service::open(scratch.0.clone(), None).await?;
    set_up(&s).await;
    let out = std::path::absolute(g.out.unwrap_or_else(|| PathBuf::from(".")))?;
    s.set_settings(Settings { download_dir: out, cookies_from: g.cookies_from, ..Settings::default() })?;
    let output = match (g.audio, g.compress) {
        (Some(a), _) => a.output(),
        (None, Some(l)) => squeeze(l, g.av1, g.everywhere, g.fast),
        (None, None) if g.text => Output::Text { timed: false },
        (None, None) => video(Container::Mp4, g.quality, !g.keep_codec, g.small),
    };
    let media = Options { output, max_mb: g.max_mb, embed_metadata: true, embed_thumbnail: true, ..Options::default() };
    let file = Options { output: Output::File, ..Options::default() };
    let new = |url: String, title: String, options: Options, referer| NewJob { referer, ..NewJob::link(url, Some(title), options) };
    let mut links = Vec::new();
    for l in &g.links {
        if l == "-" {
            let text = std::io::read_to_string(std::io::stdin())?;
            links.extend(text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string));
        } else {
            links.push(l.clone());
        }
    }
    if let Some(at) = &g.at {
        let wait = seconds_until(at)?;
        eprintln!("Waiting until {at}");
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(wait)) => {}
            () = stop_signal() => return Ok(()),
        }
    }

    let mut jobs = Vec::new();
    for link in &links {
        match s.resolve(link, g.page, None).await? {
            Resolved::Media(m) => jobs.push(new(m.url, m.title, media.clone(), None)),
            Resolved::File(f) => jobs.push(new(f.url, f.name, file.clone(), None)),
            Resolved::Collection(c) => {
                let wanted = match &g.items {
                    Some(t) => items::pick(t, c.entries.len())?,
                    None => (0..c.entries.len()).collect(),
                };
                for (i, e) in c.entries.into_iter().enumerate().filter(|(i, _)| wanted.contains(i)) {
                    let base = if output_for(e.kind) == Output::File { &file } else { &media };
                    let options = Options { group: Some(c.title.clone()), item: e.item, index: u32::try_from(i + 1).ok(), ..base.clone() };
                    jobs.push(new(e.url, e.title, options, Some(c.url.clone())));
                }
            }
        }
    }
    if g.join && jobs.len() > 1 {
        let title = jobs[0].options.group.clone().unwrap_or_else(|| "Joined".into());
        let batch = Batch { id: "cli".into(), title, join: true, list: false };
        for j in &mut jobs {
            j.batch = Some(batch.clone());
        }
    }
    finish(&s, jobs).await
}

/// Runs the jobs, showing progress until the last one is done.
async fn finish(s: &Service, mut jobs: Vec<NewJob>) -> anyhow::Result<()> {
    let mut ids = Vec::new();
    while !jobs.is_empty() {
        let batch: Vec<_> = jobs.drain(..jobs.len().min(500)).collect();
        ids.extend(s.add(LOCAL_OWNER, batch)?.into_iter().map(|j| j.id));
    }

    let mut seen: Vec<String> = ids.clone();
    let tty = std::io::stderr().is_terminal();
    let mut stop = std::pin::pin!(stop_signal());
    let (mut done, mut failed) = (0, 0);
    while !ids.is_empty() {
        let mut line = String::new();
        ids.retain(|id| {
            let Ok(j) = s.job(LOCAL_OWNER, id) else {
                return false;
            };
            match j.state {
                JobState::Done => {
                    done += 1;
                    for p in j.files.iter().filter_map(|f| f.path.as_ref()) {
                        println!("{}{}", if tty { "\r\x1b[K" } else { "" }, p.display());
                    }
                    false
                }
                JobState::Failed => {
                    failed += 1;
                    eprintln!("{}Failed: {} ({})", if tty { "\r\x1b[K" } else { "" }, j.title, j.error.map(|e| e.message).unwrap_or_default());
                    false
                }
                _ => {
                    if j.state.is_active() && line.is_empty() {
                        let pct = j.progress.total.filter(|t| *t > 0).map_or(String::new(), |t| format!("{:>3}%  ", j.progress.downloaded * 100 / t));
                        let speed = j.progress.speed.map_or(String::new(), |s| format!("{:.1} MB/s  ", s / 1e6));
                        line = format!("{pct}{speed}{}", j.progress.step.unwrap_or(j.title)).chars().take(90).collect();
                    }
                    true
                }
            }
        });
        if tty {
            eprint!("\r\x1b[K{line}");
            let _ = std::io::stderr().flush();
        }
        tokio::select! {
            () = &mut stop => {
                s.shutdown().await;
                bail!("stopped");
            }
            () = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
        if ids.is_empty() {
            // Joining them begins when the last one is there.
            tokio::time::sleep(Duration::from_millis(300)).await;
            ids = s.jobs(LOCAL_OWNER).into_iter().map(|j| j.id).filter(|i| !seen.contains(i)).collect();
            seen.extend(ids.iter().cloned());
        }
    }
    if tty {
        eprint!("\r\x1b[K");
    }
    if failed > 0 {
        bail!("{done} downloaded, {failed} failed");
    }
    Ok(())
}

/// Fetches whatever is missing before the first link, so nothing has to be
/// installed by hand.
async fn set_up(s: &Service) {
    let tty = std::io::stderr().is_terminal();
    let shown = s
        .install_missing(|p| {
            if tty {
                eprint!("\r\x1b[KGetting {} {}%", p.name.unwrap_or_default(), p.percent);
            }
        })
        .await;
    if tty {
        eprint!("\r\x1b[K");
    }
    if let Err(e) = shown {
        eprintln!("Some helpers could not be fetched: {e}");
    }
}

async fn bundle(dir: &std::path::Path, target: Option<String>) -> anyhow::Result<()> {
    // `tauri build` says what it is building for.
    let var = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
    let from_tauri = || Some(format!("{}-{}", var("TAURI_ENV_PLATFORM")?.replace("darwin", "macos"), var("TAURI_ENV_ARCH")?));
    let target = target.or_else(from_tauri).unwrap_or_else(ofa_core::tools::platform);
    let client = ofa_core::net::Clients::new(ofa_core::net::Policy::Any, None)?.file;
    let cache = std::path::absolute("target/tools-cache")?;
    for pin in ofa_core::tools::bundle(&client, &target, dir, &cache).await? {
        println!("{target}: {}", pin.url);
    }
    Ok(())
}

async fn tools(install: bool) -> anyhow::Result<()> {
    let tools = Tools::new(&paths::data_dir());
    if install {
        let client = ofa_core::net::Clients::new(ofa_core::net::Policy::Any, None)?.file;
        for t in tools.missing() {
            println!("Installing {}…", t.label());
            tools.install(&client, t, |_| ()).await?;
        }
    }
    for t in tools.status().await {
        println!("{:8} {:14} {}", t.name, t.version.as_deref().unwrap_or("missing"), t.path.map(|p| p.display().to_string()).unwrap_or_default());
    }
    Ok(())
}
