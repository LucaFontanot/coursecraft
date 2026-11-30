//! Output quality at publish: re-encoding the media the player draws or plays, renaming files
//! whose format changes, rewriting `course.json` to the new names, and a size estimate.
//!
//! Only player media is re-encoded: pictures (image, picture fill, state and state-extra images,
//! video poster, player logo and cover), sounds (audio objects and background audio) and videos.
//! Resource files (learner downloads), fonts, captions, Lottie and web objects always ship as
//! they are.

use std::collections::HashMap;
use std::sync::Arc;

use coursecraft_codecs::{
    AudioCodec, Channels, Encoded, EstimateItem, MaxSide, MediaKind, OutputQuality, PictureCodec,
    VideoCodec,
};
use coursecraft_course::{Course, MediaOwner, MediaRole, MediaScope, visit_course_media};
use coursecraft_media::PictureTarget;

use crate::PublishError;

/// One media file to re-encode.
pub struct TranscodeJob<'a> {
    /// The file's media path (`src`), for extension hints and logs.
    pub src: &'a str,
    /// The role the player uses it in.
    pub role: MediaRole,
    /// The file's bytes.
    pub bytes: &'a Arc<[u8]>,
    /// The course's output quality.
    pub quality: &'a OutputQuality,
    /// The course slide's longest side, in pixels ([`MaxSide::SlideTimes`] multiplies it).
    pub slide_long_side: u32,
    /// Progress of this file, `0.0..=1.0` (a video reports frame by frame).
    pub progress: &'a dyn Fn(f32),
    /// Polled during long work; `true` stops it with [`PublishError::Cancelled`].
    pub cancel: &'a dyn Fn() -> bool,
}

/// Re-encodes one media file for publishing.
///
/// `Ok(None)` ships the original: the settings keep it as it is, it cannot be decoded, or the
/// result would not be smaller. Only a cancel is an error.
pub trait MediaTranscoder: Send + Sync {
    /// Re-encode `job.bytes` at `job.quality`.
    ///
    /// # Errors
    /// [`PublishError::Cancelled`] when `job.cancel` asked to stop.
    fn transcode(&self, job: &TranscodeJob<'_>) -> Result<Option<Encoded>, PublishError>;
}

/// The transcoder every target has: pictures and audio, in memory. Video ships as it is.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultTranscoder;

impl MediaTranscoder for DefaultTranscoder {
    fn transcode(&self, job: &TranscodeJob<'_>) -> Result<Option<Encoded>, PublishError> {
        if (job.cancel)() {
            return Err(PublishError::Cancelled);
        }
        let out = match kind_of(job.role) {
            Some(Kind::Picture) => transcode_picture(job),
            Some(Kind::Audio) => coursecraft_codecs::reencode_audio(
                job.bytes,
                extension(job.src).as_deref(),
                &job.quality.audio,
            ),
            Some(Kind::Video) | None => None,
        };
        (job.progress)(1.0);
        Ok(out.filter(|e| e.bytes.len() < job.bytes.len()))
    }
}

fn transcode_picture(job: &TranscodeJob<'_>) -> Option<Encoded> {
    let p = &job.quality.pictures;
    let max_side = max_side_px(p.max_side, job.slide_long_side);
    let target = match p.codec {
        PictureCodec::Original if max_side.is_none() => return None,
        PictureCodec::Original => PictureTarget::Keep,
        PictureCodec::Jpeg => PictureTarget::Jpeg,
        PictureCodec::Webp => PictureTarget::Webp,
        PictureCodec::Png => PictureTarget::Png,
    };
    coursecraft_media::reencode_picture(job.bytes, target, p.quality, max_side).map(|r| Encoded {
        bytes: r.bytes,
        ext: r.ext,
    })
}

/// The longest side a picture keeps, in pixels; `None` keeps its size.
pub(crate) fn max_side_px(max_side: MaxSide, slide_long_side: u32) -> Option<u32> {
    match max_side {
        MaxSide::Original => None,
        MaxSide::SlideTimes(n) => Some(u32::from(n.max(1)).saturating_mul(slide_long_side.max(1))),
    }
}

/// What kind of media a role re-encodes as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Picture,
    Audio,
    Video,
}

/// The kind a role is re-encoded as; `None` for roles that always ship as they are.
pub(crate) fn kind_of(role: MediaRole) -> Option<Kind> {
    if role.is_player_image() || matches!(role, MediaRole::PlayerLogo | MediaRole::PlayerCover) {
        Some(Kind::Picture)
    } else {
        match role {
            MediaRole::Audio | MediaRole::BackgroundAudio => Some(Kind::Audio),
            MediaRole::Video => Some(Kind::Video),
            _ => None,
        }
    }
}

/// Whether `q` asks for any work on `kind` (so the Original preset never decodes anything).
pub(crate) fn wants_work(kind: Kind, q: &OutputQuality) -> bool {
    match kind {
        Kind::Picture => {
            q.pictures.codec != PictureCodec::Original || q.pictures.max_side != MaxSide::Original
        }
        Kind::Audio => {
            q.audio.codec != AudioCodec::Original
                || q.audio.channels != Channels::Keep
                || q.audio.sample_rate.is_some()
        }
        Kind::Video => q.video.codec != VideoCodec::Original,
    }
}

/// How a media path is used across the course.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Usage {
    /// The first role that re-encodes it, with its kind.
    pub(crate) role: Option<(MediaRole, Kind)>,
    /// Used by player roles of different kinds; never re-encoded.
    pub(crate) mixed: bool,
    /// Also a Resource file: the original stays at its path for the download.
    pub(crate) resource: bool,
    /// Also a font, caption, Lottie or web folder: never re-encoded.
    pub(crate) pinned: bool,
}

impl Usage {
    pub(crate) fn add(&mut self, role: MediaRole, owner: &MediaOwner<'_>) {
        if matches!(owner, MediaOwner::Resource { .. }) {
            self.resource = true;
            return;
        }
        match kind_of(role) {
            Some(kind) => match self.role {
                None => self.role = Some((role, kind)),
                Some((_, k)) if k != kind => self.mixed = true,
                Some(_) => {}
            },
            None => self.pinned = true,
        }
    }

    /// The role to re-encode as, when `q` asks for work on it.
    pub(crate) fn transcode_role(&self, q: &OutputQuality) -> Option<MediaRole> {
        let (role, kind) = self.role?;
        (!self.mixed && !self.pinned && wants_work(kind, q)).then_some(role)
    }
}

/// The lower-case extension of a media path, without the dot.
pub(crate) fn extension(src: &str) -> Option<String> {
    let name = src.rsplit('/').next().unwrap_or(src);
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// Whether `ext` is the extension `src` already has (`jpg` and `jpeg` count as one).
pub(crate) fn same_extension(src: &str, ext: &str) -> bool {
    let norm = |e: &str| match e {
        "jpeg" => "jpg".to_owned(),
        other => other.to_ascii_lowercase(),
    };
    extension(src).is_some_and(|have| norm(&have) == norm(ext))
}

/// A new media path for `src` written as `ext`: same folder and stem with the new extension, or
/// with `-cc`, `-cc2`, … before it until `free` accepts the name. `None` after
/// [`MAX_RENAME_ATTEMPTS`] refused names, so the original ships.
pub(crate) fn unique_name(
    src: &str,
    ext: &str,
    mut free: impl FnMut(&str) -> bool,
) -> Option<String> {
    let (dir, name) = match src.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name),
        None => (String::new(), src),
    };
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    (1..=MAX_RENAME_ATTEMPTS)
        .map(|n| match n {
            1 => format!("{dir}{stem}.{ext}"),
            2 => format!("{dir}{stem}-cc.{ext}"),
            _ => format!("{dir}{stem}-cc{}.{ext}", n - 1),
        })
        .find(|candidate| free(candidate))
}

/// Names [`unique_name`] tries before giving up.
pub(crate) const MAX_RENAME_ATTEMPTS: u32 = 64;

/// The `course.json` keys that hold a media path the player draws or plays, from
/// [`coursecraft_course::visit_course_media`]: `src` (objects, states, state extras, picture
/// fills, background audio), `poster` (video), `logo` and `cover` (player). Caption tracks
/// (`captions`) and web folders (`path`) are never re-encoded, so they are not rewritten; the
/// top-level `resources` and `fonts` lists are skipped.
pub const MEDIA_KEYS: [&str; 4] = ["src", "poster", "logo", "cover"];

/// Top-level lists whose paths always keep their original file.
const KEEP_LISTS: [&str; 2] = ["resources", "fonts"];

/// Rewrite every media path in `course_json` found in `map` (old `src` → new `src`), only in
/// [`MEDIA_KEYS`] fields and never inside the `resources` or `fonts` lists. Compact output.
///
/// # Errors
/// [`PublishError::CourseJson`] when `course_json` is not JSON.
pub fn rewrite_media_srcs(
    course_json: &str,
    map: &HashMap<String, String>,
) -> Result<String, PublishError> {
    let mut value: serde_json::Value =
        serde_json::from_str(course_json).map_err(|e| PublishError::CourseJson(e.to_string()))?;
    if let serde_json::Value::Object(root) = &mut value {
        for (key, child) in root.iter_mut() {
            if KEEP_LISTS.contains(&key.as_str()) {
                continue;
            }
            rewrite_field(key, child, map);
        }
    } else {
        rewrite_value(&mut value, map);
    }
    serde_json::to_string(&value).map_err(|e| PublishError::CourseJson(e.to_string()))
}

fn rewrite_field(key: &str, value: &mut serde_json::Value, map: &HashMap<String, String>) {
    if let serde_json::Value::String(s) = value {
        if MEDIA_KEYS.contains(&key)
            && let Some(new) = map.get(s.as_str())
        {
            new.clone_into(s);
        }
        return;
    }
    rewrite_value(value, map);
}

fn rewrite_value(value: &mut serde_json::Value, map: &HashMap<String, String>) {
    match value {
        serde_json::Value::Object(obj) => {
            for (key, child) in obj.iter_mut() {
                rewrite_field(key, child, map);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                rewrite_value(item, map);
            }
        }
        _ => {}
    }
}

/// `(original, estimated)` bytes of the media a publish of `course` writes at `q`, without
/// encoding anything. Pictures are measured from their headers; sound and video durations come
/// from container headers. Files `media` cannot find count as nothing.
pub fn estimate_package(
    course: &Course,
    media: &dyn Fn(&str) -> Option<Arc<[u8]>>,
    q: &OutputQuality,
) -> (u64, u64) {
    let mut usage: HashMap<&str, Usage> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    visit_course_media(course, MediaScope::Publishable, &mut |r| {
        if r.src.is_empty()
            || r.role == MediaRole::WebFolder
            || r.src.starts_with("http://")
            || r.src.starts_with("https://")
        {
            return;
        }
        let entry = usage.entry(r.src).or_insert_with(|| {
            order.push(r.src);
            Usage::default()
        });
        entry.add(r.role, &r.owner);
    });
    let mut items = Vec::with_capacity(order.len());
    for src in order {
        let Some(bytes) = media(src) else {
            continue;
        };
        let Some(u) = usage.get(src) else {
            continue;
        };
        let len = bytes.len() as u64;
        let role = u.role.filter(|_| !u.mixed && !u.pinned).map(|(_, k)| k);
        let item = match role {
            Some(Kind::Picture) => EstimateItem {
                kind: MediaKind::Picture,
                bytes: len,
                duration_secs: None,
                pixels: craft_image_codecs::probe_size(&bytes).ok(),
            },
            Some(Kind::Audio) => EstimateItem {
                kind: MediaKind::Audio,
                bytes: len,
                duration_secs: audio_secs(&bytes, extension(src).as_deref()),
                pixels: None,
            },
            Some(Kind::Video) => {
                let (secs, pixels) = video_probe(&bytes);
                EstimateItem {
                    kind: MediaKind::Video,
                    bytes: len,
                    duration_secs: secs,
                    pixels,
                }
            }
            None => EstimateItem {
                kind: MediaKind::Other,
                bytes: len,
                duration_secs: None,
                pixels: None,
            },
        };
        // A file shared with a Resource ships twice: the download keeps its bytes.
        if u.resource && role.is_some() {
            items.push(EstimateItem {
                kind: MediaKind::Other,
                ..item
            });
        }
        items.push(item);
    }
    let long = course.slide_size.w.max(course.slide_size.h);
    coursecraft_codecs::estimate(&items, q, long)
}

fn audio_secs(bytes: &[u8], ext: Option<&str>) -> Option<f64> {
    let info = craft_audio::probe(bytes, ext).ok()?;
    (info.sample_rate > 0).then(|| info.frames as f64 / f64::from(info.sample_rate))
}

/// Duration and frame size of a video from its container headers.
fn video_probe(bytes: &[u8]) -> (Option<f64>, Option<(u32, u32)>) {
    use craft_audio::craft_media::isobmff;
    if let Ok(file) = isobmff::open(bytes) {
        let secs = (file.timescale > 0).then(|| file.duration as f64 / f64::from(file.timescale));
        let pixels = file
            .track_of_kind(isobmff::TrackKind::Video)
            .and_then(|i| file.tracks.get(i))
            .map(|t| (t.width, t.height))
            .filter(|(w, h)| *w > 0 && *h > 0);
        return (secs.filter(|s| s.is_finite() && *s > 0.0), pixels);
    }
    // WebM and MKV: the audio track's length is the video's.
    (audio_secs(bytes, None), None)
}
