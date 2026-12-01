//! Media files carried by the editor clipboard.
//!
//! Copied objects and slides point at media by key (`src`). Pasting them into
//! another project, often running in another CourseCraft window, needs the
//! files too. The payload lists every file the copy uses with its length and a
//! content hash. The bytes travel one of two ways:
//!
//! - through a [`ClipboardMediaStash`] the host shell provides (the desktop
//!   app keeps them in a temporary folder), so the clipboard text stays small;
//! - inline as base64 when there is no stash, up to [`MAX_INLINE_MEDIA_BYTES`].
//!
//! On paste, a file the destination already has with the same bytes is reused.
//! A missing one is added; a name taken by other bytes gets a fresh name and
//! the pasted objects are pointed at it.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use base64::Engine as _;
use coursecraft_course::{MediaRole, Object, Slide};

use crate::Editor;

/// Where the host keeps clipboard media between copy and paste, across windows.
///
/// Keys come from [`stash_key`] and are checked with [`is_stash_key`] before
/// use; an implementation must still treat them as untrusted text.
pub trait ClipboardMediaStash: Send + Sync {
    /// Keep `bytes` under `key`. `false` when they could not be kept.
    fn put(&self, key: &str, bytes: &[u8]) -> bool;
    /// The bytes kept under `key`, refusing anything longer than `max_len`.
    fn get(&self, key: &str, max_len: usize) -> Option<Vec<u8>>;
}

/// Most media bytes written inline into the clipboard text, in total.
pub const MAX_INLINE_MEDIA_BYTES: usize = 8 * 1024 * 1024;

/// Most media entries read from one payload.
pub const MAX_CLIP_MEDIA_ENTRIES: usize = 4096;

/// One media file used by a clipboard payload.
#[derive(Debug, Clone)]
pub struct ClipMedia {
    /// The media key the copied objects use.
    pub src: String,
    /// Length of the file in bytes.
    pub len: u64,
    /// [`content_hash`] of the file: SHA-256, lowercase hex.
    pub hash: String,
    /// The bytes, when this process has them (copied here, or read inline).
    pub bytes: Option<Arc<[u8]>>,
    /// Whether the bytes were put in the stash under [`stash_key`].
    pub stashed: bool,
}

/// SHA-256 of `bytes` as 64 lowercase hex digits.
#[must_use]
pub fn content_hash(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    use std::fmt::Write as _;
    let digest = sha2::Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Whether `hash` looks like a [`content_hash`].
fn is_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// The stash key for a file with this hash and length: `<64 hex>-<decimal>`.
#[must_use]
pub fn stash_key(hash: &str, len: u64) -> String {
    format!("{hash}-{len}")
}

/// Whether `key` has the exact shape [`stash_key`] writes, so it can name a
/// file without reaching outside the stash.
#[must_use]
pub fn is_stash_key(key: &str) -> bool {
    let Some((hash, len)) = key.split_once('-') else {
        return false;
    };
    is_hash(hash) && !len.is_empty() && len.len() <= 20 && len.bytes().all(|b| b.is_ascii_digit())
}

impl ClipMedia {
    fn from_bytes(src: &str, bytes: &Arc<[u8]>) -> Self {
        Self {
            src: src.to_owned(),
            len: bytes.len() as u64,
            hash: content_hash(bytes),
            bytes: Some(Arc::clone(bytes)),
            stashed: false,
        }
    }

    fn key(&self) -> String {
        stash_key(&self.hash, self.len)
    }

    /// Whether `bytes` are this file.
    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.len && content_hash(bytes) == self.hash
    }
}

/// Media keys used by `visit`, with every file under a used web folder.
fn collect(
    editor: &Editor,
    visit: impl FnOnce(&mut dyn FnMut(coursecraft_course::MediaRef<'_>)),
) -> Vec<ClipMedia> {
    let mut keys = BTreeSet::new();
    let mut folders = BTreeSet::new();
    visit(&mut |r| {
        if r.role == MediaRole::WebFolder {
            folders.insert(format!("{}/", r.src));
        } else if !r.src.is_empty() {
            keys.insert(r.src.to_owned());
        }
    });
    editor
        .media
        .iter()
        .filter(|(src, _)| keys.contains(src) || folders.iter().any(|p| src.starts_with(p)))
        .map(|(src, bytes)| ClipMedia::from_bytes(src, bytes))
        .collect()
}

/// The media files `objects` use, with their bytes.
#[must_use]
pub fn for_objects(editor: &Editor, objects: &[Object]) -> Vec<ClipMedia> {
    collect(editor, |visit| {
        for object in objects {
            coursecraft_course::visit_object_media(object, visit);
        }
    })
}

/// The media files `slides` use, with their bytes.
#[must_use]
pub fn for_slides(editor: &Editor, slides: &[Slide]) -> Vec<ClipMedia> {
    collect(editor, |visit| {
        for slide in slides {
            coursecraft_course::visit_slide_media(slide, visit);
        }
    })
}

/// Put every file that has its bytes in `stash`, marking the ones kept.
pub fn stash_all(media: &mut [ClipMedia], stash: &dyn ClipboardMediaStash) {
    for item in media {
        if let Some(bytes) = item.bytes.as_ref() {
            item.stashed = stash.put(&item.key(), bytes);
        }
    }
}

/// The JSON list written under `"media"` in the clipboard text.
#[must_use]
pub fn to_json(media: &[ClipMedia]) -> serde_json::Value {
    let mut inline_left = MAX_INLINE_MEDIA_BYTES;
    let items: Vec<serde_json::Value> = media
        .iter()
        .map(|item| {
            let mut entry = serde_json::json!({
                "src": item.src,
                "len": item.len,
                "hash": item.hash,
            });
            if item.stashed {
                entry["stash"] = serde_json::json!(item.key());
            } else if let Some(bytes) = item.bytes.as_ref()
                && bytes.len() <= inline_left
            {
                inline_left -= bytes.len();
                entry["data"] =
                    serde_json::json!(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
            entry
        })
        .collect();
    serde_json::Value::Array(items)
}

/// Read the `"media"` list of a payload. Bad entries are dropped; inline bytes
/// that do not match their length and hash are dropped too.
#[must_use]
pub fn from_json(value: Option<&serde_json::Value>) -> Vec<ClipMedia> {
    let Some(items) = value.and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .take(MAX_CLIP_MEDIA_ENTRIES)
        .filter_map(|entry| {
            let src = entry.get("src")?.as_str()?;
            if !coursecraft_course::is_safe_media_path(src) {
                return None;
            }
            let len = entry.get("len")?.as_u64()?;
            let hash = entry.get("hash")?.as_str()?;
            if !is_hash(hash) {
                return None;
            }
            let hash = hash.to_owned();
            let stashed = entry
                .get("stash")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|key| key == stash_key(&hash, len));
            let mut item = ClipMedia {
                src: src.to_owned(),
                len,
                hash,
                bytes: None,
                stashed,
            };
            if let Some(data) = entry.get("data").and_then(serde_json::Value::as_str)
                && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data)
                && item.matches(&bytes)
            {
                item.bytes = Some(bytes.into());
            }
            Some(item)
        })
        .collect()
}

/// What [`bring_in`] did.
#[derive(Debug, Default)]
pub struct Imported {
    /// Pasted keys that now go by another name in this project.
    pub renames: HashMap<String, String>,
    /// Files that were neither here nor readable from the payload.
    pub missing: usize,
    /// The media store length before, to undo the additions if the paste fails.
    pub media_len_before: usize,
    /// Whether any file was added.
    pub added: bool,
}

/// Add the files of a payload this project lacks.
pub fn bring_in(editor: &mut Editor, media: &[ClipMedia]) -> Imported {
    let mut out = Imported {
        media_len_before: editor.media.len(),
        ..Imported::default()
    };
    let stash = editor.clipboard_stash.clone();
    let max_len = Editor::MAX_MEDIA_IMPORT_BYTES;
    for item in media {
        if let Some(existing) = editor.media.get(&item.src)
            && item.matches(existing)
        {
            continue;
        }
        // The same bytes under another name already here: point at those.
        if let Some(name) = editor
            .media
            .iter()
            .find(|(_, bytes)| item.matches(bytes))
            .map(|(name, _)| name.clone())
            && !item.src.starts_with("web/")
        {
            out.renames.insert(item.src.clone(), name);
            continue;
        }
        let bytes = item.bytes.clone().or_else(|| {
            if !item.stashed || usize::try_from(item.len).map_or(true, |len| len > max_len) {
                return None;
            }
            let stash = stash.as_ref()?;
            let bytes = stash.get(&item.key(), max_len)?;
            item.matches(&bytes).then(|| Arc::from(bytes))
        });
        let Some(bytes) = bytes else {
            out.missing += 1;
            continue;
        };
        if editor.media.contains(&item.src) {
            // A web folder's files are found by path, so they can't be renamed.
            if item.src.starts_with("web/") {
                out.missing += 1;
                continue;
            }
            let fresh = crate::sanitize_media_src(&item.src, &editor.media);
            editor.media.push(fresh.clone(), bytes);
            out.renames.insert(item.src.clone(), fresh);
        } else {
            editor.media.push(item.src.clone(), bytes);
        }
        out.added = true;
    }
    out
}

/// Point `objects` at the renamed media keys.
pub fn rename_in_objects(objects: &mut [Object], renames: &HashMap<String, String>) {
    if renames.is_empty() {
        return;
    }
    for object in objects {
        crate::rewrite_object_media_srcs(object, renames);
    }
}

/// Point every object of `slides` at the renamed media keys.
pub fn rename_in_slides(slides: &mut [Slide], renames: &HashMap<String, String>) {
    if renames.is_empty() {
        return;
    }
    for slide in slides {
        crate::rewrite_slide_media_srcs(slide, renames);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stash_keys_round_trip_and_refuse_paths() {
        let hash = content_hash(b"abc");
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let key = stash_key(&hash, 42);
        assert!(is_stash_key(&key));
        let upper = format!("{}-1", hash.to_ascii_uppercase());
        let slash = format!("{key}/x");
        let empty_len = format!("{hash}-");
        for bad in [
            "../etc/passwd",
            empty_len.as_str(),
            upper.as_str(),
            slash.as_str(),
            "deadbeef-1",
            "",
        ] {
            assert!(!is_stash_key(bad), "{bad}");
        }
    }

    #[test]
    fn inline_bytes_round_trip_and_bad_bytes_are_dropped() {
        let bytes: Arc<[u8]> = Arc::from(&b"picture"[..]);
        let media = vec![ClipMedia::from_bytes("a.png", &bytes)];
        let json = to_json(&media);
        let back = from_json(Some(&json));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].bytes.as_deref(), Some(&b"picture"[..]));

        let mut tampered = json.clone();
        tampered[0]["data"] =
            serde_json::json!(base64::engine::general_purpose::STANDARD.encode(b"other!!"));
        let back = from_json(Some(&tampered));
        assert!(back[0].bytes.is_none());

        let mut unsafe_src = json;
        unsafe_src[0]["src"] = serde_json::json!("../a.png");
        assert!(from_json(Some(&unsafe_src)).is_empty());
    }

    #[test]
    fn inline_bytes_stop_at_the_cap() {
        let big: Arc<[u8]> = Arc::from(vec![7u8; MAX_INLINE_MEDIA_BYTES].into_boxed_slice());
        let small: Arc<[u8]> = Arc::from(&b"x"[..]);
        let media = vec![
            ClipMedia::from_bytes("big.png", &big),
            ClipMedia::from_bytes("small.png", &small),
        ];
        let json = to_json(&media);
        assert!(json[0].get("data").is_some());
        assert!(json[1].get("data").is_none());
    }
}
