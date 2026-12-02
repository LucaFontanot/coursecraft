//! Desktop stash for media carried by the editor clipboard.
//!
//! Copying objects puts their media files in a folder of the user's config
//! directory, named by content hash and length, so a paste in another
//! CourseCraft window can read them back. Files older than a day are removed
//! on the next copy.

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use coursecraft_ui_egui::Editor;
use coursecraft_ui_egui::clipboard_media::{ClipboardMediaStash, is_stash_key};

/// How long a stashed file is kept.
const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Maximum total bytes kept in the desktop clipboard stash.
const MAX_STASH_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum number of files kept in the desktop clipboard stash.
const MAX_STASH_ENTRIES: usize = 4096;

/// Clipboard media kept as files in one folder.
pub struct FolderStash {
    dir: PathBuf,
    max_bytes: u64,
    max_entries: usize,
    max_entry_bytes: usize,
    batch_depth: AtomicUsize,
}

impl FolderStash {
    /// A stash in `dir` (created on the first copy).
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            max_bytes: MAX_STASH_BYTES,
            max_entries: MAX_STASH_ENTRIES,
            max_entry_bytes: Editor::MAX_MEDIA_IMPORT_BYTES,
            batch_depth: AtomicUsize::new(0),
        }
    }

    #[cfg(test)]
    fn with_limits(
        dir: PathBuf,
        max_bytes: u64,
        max_entries: usize,
        max_entry_bytes: usize,
    ) -> Self {
        Self {
            dir,
            max_bytes,
            max_entries,
            max_entry_bytes,
            batch_depth: AtomicUsize::new(0),
        }
    }

    fn prune(&self, incoming_bytes: u64) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let now = SystemTime::now();
        let mut kept: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
        let mut total_bytes: u64 = 0;
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let old = now
                .duration_since(modified)
                .ok()
                .is_some_and(|age| age > KEEP_FOR);
            if old {
                let _ = std::fs::remove_file(entry.path());
                continue;
            }
            let len = meta.len();
            total_bytes = total_bytes.saturating_add(len);
            kept.push((entry.path(), modified, len));
        }

        if kept.len() < self.max_entries
            && total_bytes.saturating_add(incoming_bytes) <= self.max_bytes
        {
            return;
        }

        kept.sort_by_key(|(_, modified, _)| *modified);
        let mut remaining = kept.len();
        for (path, _, len) in kept {
            if remaining < self.max_entries
                && total_bytes.saturating_add(incoming_bytes) <= self.max_bytes
            {
                break;
            }
            let _ = std::fs::remove_file(&path);
            remaining = remaining.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

impl ClipboardMediaStash for FolderStash {
    fn begin_batch(&self) {
        if self.batch_depth.fetch_add(1, Ordering::AcqRel) == 0 {
            self.prune(0);
        }
    }

    fn end_batch(&self) {
        let _ = self
            .batch_depth
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                Some(n.saturating_sub(1))
            });
    }

    fn put(&self, key: &str, bytes: &[u8]) -> bool {
        if !is_stash_key(key)
            || bytes.len() > self.max_entry_bytes
            || std::fs::create_dir_all(&self.dir).is_err()
        {
            return false;
        }
        if self.batch_depth.load(Ordering::Acquire) == 0 {
            self.prune(bytes.len() as u64);
        }
        // Always written afresh: a file already under this name is never trusted.
        crate::files::write_atomic(&self.dir.join(key), bytes).is_ok()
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
            .take((max_len as u64).saturating_add(1))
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
        let hash = coursecraft_ui_egui::clipboard_media::content_hash(b"abc");
        let key = coursecraft_ui_egui::clipboard_media::stash_key(&hash, 3);
        assert!(stash.put(&key, b"abc"));
        assert!(stash.put(&key, b"abc"));
        assert_eq!(stash.get(&key, 10).as_deref(), Some(&b"abc"[..]));
        assert!(stash.get(&key, 2).is_none());
        assert!(!stash.put("../x", b"abc"));
        assert!(stash.get("../x", 10).is_none());
        assert_eq!(stash.get(&key, usize::MAX).as_deref(), Some(&b"abc"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_enforces_entry_byte_and_count_caps_evicting_oldest() {
        let dir = std::env::temp_dir().join(format!("cc-stash-cap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stash = FolderStash::with_limits(dir.clone(), 10, 2, 6);

        let k_too_big = coursecraft_ui_egui::clipboard_media::stash_key(
            &coursecraft_ui_egui::clipboard_media::content_hash(b"1234567"),
            7,
        );
        assert!(!stash.put(&k_too_big, b"1234567"));

        let k1 = coursecraft_ui_egui::clipboard_media::stash_key(
            &coursecraft_ui_egui::clipboard_media::content_hash(b"aaaaa"),
            5,
        );
        let k2 = coursecraft_ui_egui::clipboard_media::stash_key(
            &coursecraft_ui_egui::clipboard_media::content_hash(b"bbbbb"),
            5,
        );
        let k3 = coursecraft_ui_egui::clipboard_media::stash_key(
            &coursecraft_ui_egui::clipboard_media::content_hash(b"cc"),
            2,
        );
        assert!(stash.put(&k1, b"aaaaa"));
        std::thread::sleep(Duration::from_millis(20));
        assert!(stash.put(&k2, b"bbbbb"));
        std::thread::sleep(Duration::from_millis(20));
        // Adding k3 (2 bytes) exceeds both max_entries=2 and max_bytes=10, evicting k1 (oldest).
        assert!(stash.put(&k3, b"cc"));
        assert!(stash.get(&k1, 10).is_none(), "oldest entry was evicted");
        assert!(stash.get(&k2, 10).is_some());
        assert!(stash.get(&k3, 10).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
