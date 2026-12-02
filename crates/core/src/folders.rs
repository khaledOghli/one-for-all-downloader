//! Choosing a folder on this computer from a browser page, where there is no
//! system dialog for it.

use crate::{Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    pub path: PathBuf,
    pub parent: Option<PathBuf>,
    pub folders: Vec<Folder>,
    /// Where people usually save things, and other disks.
    pub places: Vec<Folder>,
    pub writable: bool,
}

pub fn list(path: Option<&Path>, usual: &Path) -> Result<Listing> {
    let mut path = path.unwrap_or(usual).to_path_buf();
    if !path.is_absolute() {
        return Err(Error::invalid("That is not a full path"));
    }
    // The usual folder may not exist yet, or the disk it is on may be gone.
    while !path.is_dir() {
        path = path.parent().map(Path::to_path_buf).ok_or(Error::NotFound)?;
    }
    let mut folders: Vec<Folder> = std::fs::read_dir(&path)
        .map_err(|_| Error::invalid("That folder cannot be opened"))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| Folder { name: e.file_name().to_string_lossy().into_owned(), path: e.path() })
        .filter(|f| !f.name.starts_with(['.', '$']))
        .collect();
    folders.sort_by_key(|f| f.name.to_lowercase());
    folders.truncate(2000);
    Ok(Listing { writable: is_writable(&path), parent: path.parent().map(Path::to_path_buf), folders, places: places(usual), path })
}

pub fn create(parent: &Path, name: &str) -> Result<PathBuf> {
    if !parent.is_absolute() || !parent.is_dir() || name.trim().is_empty() {
        return Err(Error::invalid("Type a name for the new folder"));
    }
    let path = parent.join(crate::paths::safe_name(name));
    std::fs::create_dir_all(&path).map_err(|_| Error::invalid("A folder cannot be made there"))?;
    Ok(path)
}

/// Permissions only tell half of it, so it is tried.
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ofa-{}", uuid::Uuid::new_v4().simple()));
    let ok = std::fs::write(&probe, "").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn places(usual: &Path) -> Vec<Folder> {
    let mut all = vec![Folder { name: "One for All".into(), path: usual.to_path_buf() }];
    if let Some(u) = directories::UserDirs::new() {
        let known = [
            ("Home", Some(u.home_dir())),
            ("Downloads", u.download_dir()),
            ("Desktop", u.desktop_dir()),
            ("Movies", u.video_dir()),
            ("Music", u.audio_dir()),
            ("Pictures", u.picture_dir()),
            ("Documents", u.document_dir()),
        ];
        all.extend(known.into_iter().filter_map(|(n, p)| Some(Folder { name: n.into(), path: p?.to_path_buf() })));
    }
    let roots: Vec<PathBuf> = if cfg!(windows) {
        (b'C'..=b'Z').map(|d| PathBuf::from(format!("{}:\\", char::from(d)))).filter(|p| p.is_dir()).collect()
    } else {
        ["/Volumes", "/media", "/mnt"]
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    };
    all.extend(
        roots
            .into_iter()
            .take(20)
            .map(|p| Folder { name: p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()), path: p }),
    );
    let mut seen = std::collections::HashSet::new();
    all.retain(|f| seen.insert(f.path.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_creates_and_falls_back() {
        let d = tempfile::tempdir().unwrap();
        for n in ["b", "A", ".hidden"] {
            std::fs::create_dir(d.path().join(n)).unwrap();
        }
        std::fs::write(d.path().join("file"), "").unwrap();
        let l = list(Some(d.path()), d.path()).unwrap();
        assert_eq!(l.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["A", "b"]);
        assert!(l.writable && l.parent.is_some());
        assert_eq!(list(Some(&d.path().join("gone/deeper")), d.path()).unwrap().path, d.path(), "a folder that is gone");
        assert!(list(Some(Path::new("relative")), d.path()).is_err());
        let made = create(d.path(), "my/../new").unwrap();
        assert!(made.is_dir() && made.parent() == Some(d.path()), "{made:?}");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 5, "the test for writing must leave nothing");
    }
}
