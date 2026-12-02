//! Desktop stash for media carried by the editor clipboard.
//!
//! Copying objects puts their media files in a folder of the user's config
//! directory, named by content hash and length, so a paste in another
//! CourseCraft window can read them back. Files older than a day are removed
//! on the next copy.

use std::collections::{HashSet, VecDeque};
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use coursecraft_ui_egui::Editor;
use coursecraft_ui_egui::clipboard_media::{ClipboardMediaStash, is_stash_key};

/// How long a stashed file is kept.
const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// Maximum total bytes kept in the desktop clipboard stash.
const MAX_STASH_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum number of files kept in the desktop clipboard stash.
const MAX_STASH_ENTRIES: usize = 4096;

#[derive(Default)]
struct BatchState {
    depth: usize,
    /// Prior entries in the stash folder, oldest first: `(path, len)`.
    prior: VecDeque<(PathBuf, u64)>,
    /// Total bytes in the stash (prior + current batch).
    total_bytes: u64,
    /// Total entries in the stash (prior + current batch).
    total_entries: usize,
    /// Keys already written in this batch.
    batch_keys: HashSet<String>,
}

/// Clipboard media kept as files in one folder.
pub struct FolderStash {
    dir: PathBuf,
    max_bytes: u64,
    max_entries: usize,
    max_entry_bytes: usize,
    batch: Mutex<BatchState>,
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
            batch: Mutex::new(BatchState::default()),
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
            batch: Mutex::new(BatchState::default()),
        }
    }

    fn lock_batch(&self) -> MutexGuard<'_, BatchState> {
        self.batch.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn scan_dir(&self) -> (VecDeque<(PathBuf, u64)>, u64) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return (VecDeque::new(), 0);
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

        kept.sort_by_key(|(_, modified, _)| *modified);
        let prior = kept.into_iter().map(|(path, _, len)| (path, len)).collect();
        (prior, total_bytes)
    }

    fn prune(&self, incoming_bytes: u64, incoming_entries: usize) {
        let (prior, mut total_bytes) = self.scan_dir();
        let mut remaining = prior.len();
        if remaining.saturating_add(incoming_entries) <= self.max_entries
            && total_bytes.saturating_add(incoming_bytes) <= self.max_bytes
        {
            return;
        }

        for (path, len) in prior {
            if remaining.saturating_add(incoming_entries) <= self.max_entries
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
        let mut state = self.lock_batch();
        if state.depth == 0 {
            self.prune(0, 0);
            let (prior, total_bytes) = self.scan_dir();
            state.total_entries = prior.len();
            state.total_bytes = total_bytes;
            state.prior = prior;
            state.batch_keys.clear();
        }
        state.depth = state.depth.saturating_add(1);
    }

    fn end_batch(&self) {
        let mut state = self.lock_batch();
        state.depth = state.depth.saturating_sub(1);
        if state.depth == 0 {
            state.prior.clear();
            state.batch_keys.clear();
            state.total_bytes = 0;
            state.total_entries = 0;
        }
    }

    fn put(&self, key: &str, bytes: &[u8]) -> bool {
        if !is_stash_key(key)
            || bytes.len() > self.max_entry_bytes
            || std::fs::create_dir_all(&self.dir).is_err()
        {
            return false;
        }
        let incoming_len = bytes.len() as u64;
        let target_path = self.dir.join(key);
        let mut state = self.lock_batch();
        if state.depth == 0 {
            if self.max_entries == 0 || incoming_len > self.max_bytes {
                return false;
            }
            self.prune(incoming_len, 1);
            // Always written afresh: a file already under this name is never trusted.
            return crate::files::write_atomic(&target_path, bytes).is_ok();
        }

        if state.batch_keys.contains(key) {
            return crate::files::write_atomic(&target_path, bytes).is_ok();
        }

        if let Some(pos) = state.prior.iter().position(|(p, _)| p == &target_path) {
            if crate::files::write_atomic(&target_path, bytes).is_err() {
                return false;
            }
            state.prior.remove(pos);
            state.batch_keys.insert(key.to_owned());
            return true;
        }

        while state.total_entries.saturating_add(1) > self.max_entries
            || state.total_bytes.saturating_add(incoming_len) > self.max_bytes
        {
            let Some((old_path, old_len)) = state.prior.pop_front() else {
                return false;
            };
            let _ = std::fs::remove_file(&old_path);
            state.total_entries = state.total_entries.saturating_sub(1);
            state.total_bytes = state.total_bytes.saturating_sub(old_len);
        }

        if crate::files::write_atomic(&target_path, bytes).is_err() {
            return false;
        }
        state.total_entries = state.total_entries.saturating_add(1);
        state.total_bytes = state.total_bytes.saturating_add(incoming_len);
        state.batch_keys.insert(key.to_owned());
        true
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

    #[test]
    fn stash_all_enforces_caps_evicting_only_prior_entries() {
        use coursecraft_ui_egui::clipboard_media::{ClipMedia, content_hash, stash_all, stash_key};
        use std::sync::Arc;

        let dir = std::env::temp_dir().join(format!("cc-stash-batch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stash = FolderStash::with_limits(dir.clone(), 10, 2, 10);

        let prior_bytes = b"123456";
        let prior_key = stash_key(&content_hash(prior_bytes), prior_bytes.len() as u64);
        assert!(stash.put(&prior_key, prior_bytes));

        // Begin/end with zero incoming items must not evict when at <= max_entries.
        let prior2_bytes = b"78";
        let prior2_key = stash_key(&content_hash(prior2_bytes), prior2_bytes.len() as u64);
        assert!(stash.put(&prior2_key, prior2_bytes));
        stash.begin_batch();
        stash.end_batch();
        assert!(stash.get(&prior_key, 10).is_some());
        assert!(stash.get(&prior2_key, 10).is_some());

        let make_item = |src: &str, data: &[u8]| ClipMedia {
            src: src.to_owned(),
            len: data.len() as u64,
            hash: content_hash(data),
            bytes: Some(Arc::from(data)),
            stashed: false,
        };
        let mut items = vec![
            make_item("a.png", b"aaaaa"),
            make_item("b.png", b"bbbbb"),
            make_item("c.png", b"c"),
        ];
        stash_all(&mut items, &stash);

        assert!(
            items[0].stashed,
            "first batch item fits after evicting prior"
        );
        assert!(
            items[1].stashed,
            "second batch item fits after evicting prior"
        );
        assert!(
            !items[2].stashed,
            "third item exceeds both max_bytes=10 and max_entries=2 for the batch alone"
        );
        assert!(
            stash.get(&prior_key, 10).is_none(),
            "prior entry was evicted"
        );
        assert!(
            stash.get(&prior2_key, 10).is_none(),
            "prior entry 2 was evicted"
        );
        assert!(
            stash
                .get(&stash_key(&items[0].hash, items[0].len), 10)
                .is_some(),
            "first freshly stashed sibling was not evicted"
        );
        assert!(
            stash
                .get(&stash_key(&items[1].hash, items[1].len), 10)
                .is_some(),
            "second freshly stashed sibling was not evicted"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
