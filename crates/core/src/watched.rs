//! Folders whose new files are converted by themselves.

use crate::model::{EntryKind, NewJob, Options};
use crate::service::{LOCAL_OWNER, Service, files_in, stem_of};
use crate::sniff;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(3);

/// What was in a folder at the last look.
#[derive(Default)]
struct Known {
    /// Dealt with, or there before the folder was watched.
    done: HashSet<PathBuf>,
    /// Still being written, for as long as the size changes.
    growing: HashMap<PathBuf, u64>,
}

impl Known {
    /// The files that are complete and new.
    fn fresh(&mut self, now: Vec<(PathBuf, u64)>) -> Vec<PathBuf> {
        let there: HashSet<PathBuf> = now.iter().map(|(p, _)| p.clone()).collect();
        // A file that goes and comes back is a new one.
        self.done.retain(|p| there.contains(p));
        self.growing.retain(|p, _| there.contains(p));
        let mut ready = Vec::new();
        for (path, size) in now {
            if self.done.contains(&path) {
                continue;
            }
            if size > 0 && self.growing.get(&path) == Some(&size) {
                self.growing.remove(&path);
                self.done.insert(path.clone());
                ready.push(path);
            } else {
                self.growing.insert(path, size);
            }
        }
        ready
    }
}

async fn media_in(dir: &Path) -> Option<Vec<(PathBuf, u64)>> {
    let mut all = Vec::new();
    for p in files_in(dir).await.ok()? {
        let name = p.file_name()?.to_string_lossy().into_owned();
        let media = matches!(sniff::kind_of(&name), Some(EntryKind::Video | EntryKind::Audio | EntryKind::Image));
        if media
            && !name.starts_with('.')
            && let Ok(m) = tokio::fs::metadata(&p).await
        {
            all.push((p, m.len()));
        }
    }
    Some(all)
}

impl Service {
    pub(crate) async fn keep_watching(self) {
        if self.hosted().is_some() {
            return;
        }
        let mut folders: HashMap<PathBuf, Known> = HashMap::new();
        loop {
            tokio::select! {
                () = self.0.shutdown.cancelled() => return,
                () = tokio::time::sleep(LOOK_EVERY) => {}
            }
            let watched = self.settings().watched;
            folders.retain(|p, _| watched.iter().any(|w| !w.paused && w.path == *p));
            for w in watched.into_iter().filter(|w| !w.paused) {
                let Some(now) = media_in(&w.path).await else { continue };
                let Some(known) = folders.get_mut(&w.path) else {
                    // What was there before is left alone.
                    folders.insert(w.path, Known { done: now.into_iter().map(|(p, _)| p).collect(), ..Known::default() });
                    continue;
                };
                for path in known.fresh(now) {
                    let options = Options { filename: Some(stem_of(&path).to_string()), folder: w.options.folder.clone(), ..w.options.clone() };
                    let job =
                        NewJob { input: Some(path.clone()), ..NewJob::link("", path.file_name().map(|n| n.to_string_lossy().into_owned()), options) };
                    if let Err(e) = self.add(LOCAL_OWNER, vec![job]) {
                        tracing::warn!("{} could not be converted: {e}", path.display());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_taken_once_and_when_complete() {
        let f = |size| vec![(PathBuf::from("/in/a.mov"), size)];
        let mut k = Known::default();
        assert!(k.fresh(f(0)).is_empty(), "empty files are being created");
        assert!(k.fresh(f(0)).is_empty());
        assert!(k.fresh(f(10)).is_empty());
        assert!(k.fresh(f(20)).is_empty(), "still growing");
        assert_eq!(k.fresh(f(20)).len(), 1);
        assert!(k.fresh(f(20)).is_empty(), "only once");
        assert!(k.fresh(Vec::new()).is_empty());
        k.fresh(f(20));
        assert_eq!(k.fresh(f(20)).len(), 1, "came back");
    }
}
