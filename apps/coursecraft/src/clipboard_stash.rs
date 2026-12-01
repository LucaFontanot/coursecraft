//! Desktop stash for media carried by the editor clipboard.
//!
//! Copying objects puts their media files in a folder of the user's config
//! directory, named by content hash and length, so a paste in another
//! CourseCraft window can read them back. Files older than a day are removed
//! on the next copy.

use std::io::Read as _;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use coursecraft_ui_egui::clipboard_media::{ClipboardMediaStash, is_stash_key};

/// How long a stashed file is kept.
const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Clipboard media kept as files in one folder.
pub struct FolderStash {
    dir: PathBuf,
}

impl FolderStash {
    /// A stash in `dir` (created on the first copy).
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let now = SystemTime::now();
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > KEEP_FOR);
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

impl ClipboardMediaStash for FolderStash {
    fn put(&self, key: &str, bytes: &[u8]) -> bool {
        if !is_stash_key(key) || std::fs::create_dir_all(&self.dir).is_err() {
            return false;
        }
        self.prune();
        let path = self.dir.join(key);
        // Same key, same bytes: a file already there only needs a fresh date.
        if std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64) {
            if let Ok(file) = std::fs::File::options().append(true).open(&path) {
                let _ = file.set_modified(SystemTime::now());
            }
            return true;
        }
        crate::files::write_atomic(&path, bytes).is_ok()
    }

    fn get(&self, key: &str, max_len: usize) -> Option<Vec<u8>> {
        if !is_stash_key(key) {
            return None;
        }
        let path = self.dir.join(key);
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > max_len as u64 {
            return None;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&path)
            .ok()?
            .take(max_len as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() <= max_len).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_then_get_round_trips_and_refuses_bad_keys() {
        let dir = std::env::temp_dir().join(format!("cc-stash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stash = FolderStash::new(dir.clone());
        let key = coursecraft_ui_egui::clipboard_media::stash_key(1, 3);
        assert!(stash.put(&key, b"abc"));
        assert!(stash.put(&key, b"abc"));
        assert_eq!(stash.get(&key, 10).as_deref(), Some(&b"abc"[..]));
        assert!(stash.get(&key, 2).is_none());
        assert!(!stash.put("../x", b"abc"));
        assert!(stash.get("../x", 10).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
