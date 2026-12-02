//! End-to-end tests of the queue and the native engine against a local server.

#![allow(clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use ofa_core::model::{Job, JobState, NewJob, Options, Output, Settings};
use ofa_core::{ErrorCode, Hosted, Service};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

struct Srv {
    data: Vec<u8>,
    etag: AtomicU32,
    flaky: AtomicU32,
    sent: AtomicU64,
    delay_ms: u64,
}

fn body(len: usize) -> Vec<u8> {
    let mut x = 0x2545_f491u32;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

async fn ranged(State(s): State<Arc<Srv>>, h: HeaderMap) -> Response {
    let total = s.data.len();
    let etag = format!("v{}", s.etag.load(Ordering::SeqCst));
    let range = h.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).and_then(|v| v.split_once('-'));
    // Like Wikimedia: any If-Range gets the whole file.
    let if_range_ok = h.get(header::IF_RANGE).is_none();
    let (status, a, b) = match range {
        Some((a, b)) if if_range_ok => (StatusCode::PARTIAL_CONTENT, a.parse().unwrap(), b.parse::<usize>().unwrap().min(total - 1)),
        _ => (StatusCode::OK, 0, total - 1),
    };
    // Plain compare-and-swap: the helpers for this were renamed between Rust versions.
    let left = s.flaky.load(Ordering::SeqCst);
    if b > 0 && left > 0 && s.flaky.compare_exchange(left, left - 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        return Response::builder().status(503).body(Body::empty()).unwrap();
    }
    s.sent.fetch_add((b - a + 1) as u64, Ordering::SeqCst);
    let delay = s.delay_ms;
    let chunks: Vec<Vec<u8>> = s.data[a..=b].chunks(64 * 1024).map(<[u8]>::to_vec).collect();
    let stream = futures_util::stream::unfold(chunks.into_iter(), move |mut it| async move {
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        it.next().map(|c| (Ok::<_, std::io::Error>(c), it))
    });
    Response::builder()
        .status(status)
        .header(header::ETAG, etag)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, b - a + 1)
        .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{total}"))
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn plain(State(s): State<Arc<Srv>>) -> Response {
    Response::builder().header(header::CONTENT_DISPOSITION, "attachment; filename=\"../../evil.bin\"").body(Body::from(s.data.clone())).unwrap()
}

async fn serve(len: usize, delay_ms: u64) -> (Arc<Srv>, String) {
    let s = Arc::new(Srv { data: body(len), etag: AtomicU32::new(1), flaky: AtomicU32::new(0), sent: AtomicU64::new(0), delay_ms });
    let app = Router::new().route("/file.bin", get(ranged)).route("/plain", get(plain)).with_state(s.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (s, base)
}

async fn service(dir: &Path) -> Service {
    let s = Service::open(dir.join("data"), None).await.unwrap();
    s.set_settings(Settings { download_dir: dir.join("dl"), ..s.settings() }).unwrap();
    s
}

fn job(url: &str) -> NewJob {
    NewJob {
        url: url.into(),
        title: None,
        site: None,
        thumbnail: None,
        referer: None,
        options: Options { output: Output::File, ..Options::default() },
        start_at: None,
        input: None,
        more: Vec::new(),
        uploads: Vec::new(),
        batch: None,
    }
}

async fn wait(s: &Service, id: &str, f: impl Fn(&Job) -> bool) -> Job {
    for _ in 0..600 {
        let j = s.job("local", id).unwrap();
        if f(&j) {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out: {:?}", s.job("local", id).unwrap());
}

fn finished(j: &Job) -> bool {
    matches!(j.state, JobState::Done | JobState::Failed)
}

#[tokio::test]
async fn segmented_download_is_byte_exact_and_survives_errors() {
    let (srv, base) = serve(9 << 20 | 12345, 0).await;
    srv.flaky.store(4, Ordering::SeqCst);
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    let id = s.add("local", vec![job(&format!("{base}/file.bin"))]).unwrap()[0].id.clone();
    let j = wait(&s, &id, finished).await;
    assert_eq!(j.state, JobState::Done, "{:?}", j.error);
    assert!(std::fs::read(j.files[0].path.as_ref().unwrap()).unwrap() == srv.data);
    assert!(!d.path().join("data/work").join(&id).exists());
}

#[tokio::test]
async fn pause_and_resume_after_restart_reuses_pieces() {
    let (srv, base) = serve(12 << 20, 15).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    let id = s.add("local", vec![job(&format!("{base}/file.bin"))]).unwrap()[0].id.clone();
    wait(&s, &id, |j| j.progress.pieces.as_deref().is_some_and(|p| p.matches('#').count() >= 4)).await;
    s.pause("local", &id).unwrap();
    s.shutdown().await;
    assert_eq!(s.job("local", &id).unwrap().state, JobState::Paused);
    drop(s);

    let before = srv.sent.swap(0, Ordering::SeqCst);
    let s = Service::open(d.path().join("data"), None).await.unwrap();
    assert_eq!(s.job("local", &id).unwrap().state, JobState::Paused);
    s.resume("local", &id).unwrap();
    let j = wait(&s, &id, finished).await;
    assert_eq!(j.state, JobState::Done, "{:?}", j.error);
    assert!(std::fs::read(j.files[0].path.as_ref().unwrap()).unwrap() == srv.data);
    let after = srv.sent.load(Ordering::SeqCst);
    assert!(after < srv.data.len() as u64, "resume fetched everything again ({before} then {after})");
}

#[tokio::test]
async fn a_changed_file_is_never_spliced() {
    let (srv, base) = serve(24 << 20, 40).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    let id = s.add("local", vec![job(&format!("{base}/file.bin"))]).unwrap()[0].id.clone();
    wait(&s, &id, |j| j.progress.downloaded > 1 << 20).await;
    srv.etag.store(2, Ordering::SeqCst);
    let j = wait(&s, &id, finished).await;
    assert_eq!(j.state, JobState::Failed);
    s.resume("local", &id).unwrap();
    let j = wait(&s, &id, |j| j.state == JobState::Done).await;
    assert!(std::fs::read(j.files[0].path.as_ref().unwrap()).unwrap() == srv.data);
}

#[tokio::test]
async fn servers_without_ranges_work_and_names_stay_inside() {
    let (srv, base) = serve(300_000, 0).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    let url = format!("{base}/plain");
    let ids: Vec<_> = s.add("local", vec![job(&url), job(&url)]).unwrap().into_iter().map(|j| j.id).collect();
    for id in &ids {
        let j = wait(&s, id, finished).await;
        assert_eq!(j.state, JobState::Done, "{:?}", j.error);
        let p = j.files[0].path.clone().unwrap();
        assert_eq!(p.parent().unwrap(), d.path().join("dl"));
        assert!(std::fs::read(p).unwrap() == srv.data);
    }
    assert_eq!(std::fs::read_dir(d.path().join("dl")).unwrap().count(), 2);
}

#[tokio::test]
async fn parallel_limit_removal_and_schedule() {
    let (_srv, base) = serve(8 << 20, 40).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    s.set_settings(Settings { parallel: 1, ..s.settings() }).unwrap();
    let url = format!("{base}/file.bin");
    let mut later = job(&url);
    later.start_at = Some(ofa_core::service::now() + 3600);
    let ids: Vec<_> = s.add("local", vec![job(&url), job(&url), later]).unwrap().into_iter().map(|j| j.id).collect();
    wait(&s, &ids[0], |j| j.state == JobState::Running).await;
    assert_eq!(s.job("local", &ids[1]).unwrap().state, JobState::Queued);
    assert_eq!(s.job("local", &ids[2]).unwrap().state, JobState::Scheduled);
    s.remove("local", &ids[0], true).await.unwrap();
    wait(&s, &ids[1], |j| j.state == JobState::Running).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!d.path().join("data/work").join(&ids[0]).exists());
    s.resume("local", &ids[2]).unwrap();
    assert_eq!(s.job("local", &ids[2]).unwrap().state, JobState::Queued);
    s.shutdown().await;
}

#[tokio::test]
async fn owners_cannot_touch_each_other() {
    let (_srv, base) = serve(1000, 0).await;
    let d = tempfile::tempdir().unwrap();
    let s = service(d.path()).await;
    let id = s.add("alice", vec![job(&format!("{base}/file.bin"))]).unwrap()[0].id.clone();
    assert!(s.job("bob", &id).is_err());
    assert!(s.pause("bob", &id).is_err());
    assert!(s.remove("bob", &id, true).await.is_err());
    assert!(s.file("bob", &id, 0).is_err());
    assert!(s.jobs("bob").is_empty());
}

#[tokio::test]
async fn hosted_mode_refuses_private_targets_and_settings() {
    let (_srv, base) = serve(1000, 0).await;
    let d = tempfile::tempdir().unwrap();
    let s = Service::open(d.path().to_path_buf(), Some(Hosted { max_open_jobs: 1, ..Hosted::default() })).await.unwrap();
    assert_eq!(s.resolve(&format!("{base}/file.bin"), false, None).await.unwrap_err().code(), ErrorCode::Blocked);
    assert!(s.add("v", vec![job(&format!("{base}/file.bin"))]).is_err());
    assert!(s.set_settings(Settings::default()).is_err());
    assert_eq!(s.resolve("file:///etc/passwd", false, None).await.unwrap_err().code(), ErrorCode::Invalid);
    let two = vec![job("https://example.com/a.zip"), job("https://example.com/b.zip")];
    assert_eq!(s.add("v", two).unwrap_err().code(), ErrorCode::Limit);
}
