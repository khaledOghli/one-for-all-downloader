//! Where things live, and turning untrusted names into safe file names.

use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OFA_DATA_DIR") {
        return PathBuf::from(dir);
    }
    directories::ProjectDirs::from("dev", "one-for-all", "OneForAll")
        .map(|d| d.data_local_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".data"))
}

pub fn default_download_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|d| d.download_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| data_dir().join("downloads"))
        .join("One for All")
}

/// Readable by this user only: whoever has it is signed in as them.
pub fn write_private(file: &Path, bytes: &[u8]) -> crate::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    Ok(std::io::Write::write_all(&mut o.open(file)?, bytes)?)
}

/// A single safe path component: no separators, control characters, trailing
/// dots, or names Windows reserves. Never empty, never `.` or `..`.
pub fn safe_name(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    while s.len() > 180 {
        s.pop();
    }
    let s = s.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.ends_with(|c: char| c.is_ascii_digit()));
    match () {
        () if s.is_empty() => "download".into(),
        () if reserved => format!("_{s}"),
        () => s,
    }
}

/// Like [`safe_name`] but keeps the extension when the name must be shortened.
pub fn safe_file_name(raw: &str) -> String {
    let p = Path::new(raw);
    match (p.file_stem(), p.extension()) {
        (Some(stem), Some(ext)) if ext.len() <= 10 && !raw.contains(['/', '\\']) => {
            let stem: String = safe_name(&stem.to_string_lossy());
            format!("{}.{}", stem, safe_name(&ext.to_string_lossy()))
        }
        _ => safe_name(raw),
    }
}

/// Takes `dir/name`, or `dir/name (2)` and so on if something is already there.
/// The file is created empty, so a parallel download cannot take the same name.
pub fn claim_path(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1u32;
    loop {
        let path = if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}){ext}")) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Moves a file, copying when source and target are on different volumes.
pub async fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(from, to).await?;
    tokio::fs::remove_file(from).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_escape_their_folder() {
        for bad in ["../../etc/passwd", "..", ".", "", "a/b", "a\\b", "\0", "  ..  "] {
            let s = safe_name(bad);
            assert!(!s.is_empty() && s != "." && s != "..", "{bad:?} -> {s:?}");
            assert!(!s.contains(['/', '\\', '\0']), "{bad:?} -> {s:?}");
        }
        assert_eq!(safe_name("CON"), "_CON");
        assert_eq!(safe_name("com1.txt"), "_com1.txt");
        assert_eq!(safe_name("عنوان الفيديو"), "عنوان الفيديو");
    }

    #[test]
    fn long_names_keep_extension() {
        let s = safe_file_name(&format!("{}.mp4", "é".repeat(400)));
        assert!(s.ends_with(".mp4") && s.len() < 200);
    }

    #[test]
    fn claimed_names_are_unique_even_in_parallel() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.mp4"), "").unwrap();
        let claim = || claim_path(d.path(), "a.mp4").unwrap();
        let mut all: Vec<_> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..16).map(|_| s.spawn(claim)).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 16);
        assert!(all.contains(&d.path().join("a (2).mp4")));
    }
}
