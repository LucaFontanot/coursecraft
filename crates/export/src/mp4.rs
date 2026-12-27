//! MP4 export (desktop only).
//!
//! Runs one [`Player`] through the linear play order on an export clock,
//! drawing every frame with the same compositor the player uses, and writes
//! H.264 video plus mixed AAC audio through the OS encoder.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coursecraft_course::{Action, ClipMap, Course, ObjectKind, Slide, SlideTarget};
use coursecraft_logic::{Effect, Input, MediaOp, Player};
use coursecraft_media::{Cue, to_srt};
use coursecraft_playback::{MediaKind, VideoFrame};
use coursecraft_render::{
    CaptionStore, MAX_RENDER_WIDTH, MIN_RENDER_WIDTH, MediaFetch, MediaSource, OffscreenRenderer,
    find_media_target,
};
use coursecraft_video::VideoFile;
use coursecraft_video::mp4::{AudioSettings, Mp4Settings, Mp4Writer};

use crate::audio_gain::ClipPlay;
use crate::audio_mix::{AudioMixer, SAMPLE_RATE};
use crate::caption_track::{CaptionTrack, cap_shown};

/// How an export carries the captions of the course's audio and video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptionMode {
    /// No captions.
    #[default]
    None,
    /// A SubRip file beside the video, with the video's name and `.srt`.
    File,
    /// Drawn into the picture in the course's caption style.
    Burned,
}

/// Options for an MP4 export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mp4Options {
    /// Video width in pixels (1280 or 1920 for the usual export sizes).
    pub width: u32,
    /// Frames per second.
    pub fps: u32,
    /// Hold after a slide's timeline ends before pressing Next.
    pub slide_tail_ms: u32,
    /// Hard limit for the whole export, in milliseconds (2 hours by default).
    pub max_total_ms: u64,
    /// What to do with captions.
    pub captions: CaptionMode,
    /// Whether [`CaptionMode::File`] may replace a caption file that is already
    /// there. Set it only when the user agreed.
    pub replace_captions: bool,
}

impl Default for Mp4Options {
    fn default() -> Self {
        Self {
            width: 1280,
            fps: 30,
            slide_tail_ms: 500,
            max_total_ms: 2 * 60 * 60 * 1000,
            captions: CaptionMode::None,
            replace_captions: false,
        }
    }
}

/// Progress reported after every written frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportProgress {
    /// Zero-based index of the slide being drawn.
    pub slide_index: usize,
    /// Number of slides in the play order.
    pub slide_total: usize,
    /// Frames written so far.
    pub frames_written: u64,
    /// Export clock time in milliseconds.
    pub elapsed_ms: u64,
}

/// What an export produced.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportReport {
    /// Duration of the written track in milliseconds.
    pub duration_ms: u64,
    /// Number of video frames written.
    pub frames: u64,
    /// Question slides drawn without an answer.
    pub skipped_questions: Vec<String>,
    /// Slides whose triggers would have branched away from the linear path.
    pub branch_slides: Vec<String>,
    /// Non-fatal problems (missing or undecodable media, runtime warnings).
    pub warnings: Vec<String>,
    /// The caption file written beside the video, for [`CaptionMode::File`].
    pub caption_file: Option<PathBuf>,
}

/// Why an export could not finish.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The course is not valid and cannot run in the player.
    #[error("course is not playable: {0:?}")]
    NotPlayable(Vec<String>),
    /// The compositor could not draw a frame, or the options are invalid.
    #[error("render failed: {0}")]
    Render(String),
    /// Media could not be prepared.
    #[error("media failed: {0}")]
    Media(String),
    /// The OS encoder failed.
    #[error("encoder failed: {0}")]
    Encoder(String),
    /// The progress callback asked to stop.
    #[error("export cancelled")]
    Cancelled,
    /// The export reached [`Mp4Options::max_total_ms`].
    #[error("export is longer than the configured limit")]
    TooLong,
}

/// Synchronous byte source for media used by an export.
///
/// Export runs offline, so a missing asset is final rather than pending.
pub trait ExportMedia {
    /// Bytes for the media source `src`, or `None` when it is missing.
    fn bytes(&self, src: &str) -> Option<Arc<[u8]>>;
}

/// Export `course` to an MP4 at `out`, following the linear play path.
///
/// `progress` is called after every frame; returning `false` cancels the
/// export, deletes the partial file, and returns [`ExportError::Cancelled`].
///
/// # Errors
/// Returns an [`ExportError`] for an unplayable course, invalid options, a
/// render or encoder failure, cancellation, or the configured time limit.
pub fn export_mp4(
    course: &Course,
    media: &dyn ExportMedia,
    out: &Path,
    options: &Mp4Options,
    progress: &mut dyn FnMut(&ExportProgress) -> bool,
) -> Result<ExportReport, ExportError> {
    // Record what a learner sees: master triggers and playing master objects in each slide.
    let play = course.for_play();
    let course: &Course = &play;
    let width = checked_width(options.width)?;
    let height = frame_height(course, width)?;
    let fps = options.fps.clamp(1, 60);
    let settings = Mp4Settings {
        width,
        height,
        fps,
        audio: Some(AudioSettings {
            sample_rate: SAMPLE_RATE,
            channels: 2,
        }),
        video_bitrate_bps: 0,
    };
    // Everything is written to a partial file beside `out`. A file already at
    // `out` is replaced only after the export succeeded, so a failed or
    // cancelled export never costs the user the old video.
    let partial = partial_path(out);
    let _ = std::fs::remove_file(&partial);
    let mut writer = Mp4Writer::create(&partial, settings).map_err(encoder)?;

    match run_export(course, media, options, progress, &mut writer, width, fps) {
        Ok((mut report, cues)) => match writer.finish() {
            Ok(()) => match replace_file(&partial, out) {
                Ok(()) => {
                    if options.captions == CaptionMode::File {
                        write_caption_file(out, &cues, options.replace_captions, &mut report);
                    }
                    Ok(report)
                }
                Err(error) => {
                    let _ = std::fs::remove_file(&partial);
                    Err(ExportError::Encoder(format!("{}: {error}", out.display())))
                }
            },
            Err(error) => {
                let _ = std::fs::remove_file(&partial);
                Err(encoder(error))
            }
        },
        Err(error) => {
            drop(writer);
            let _ = std::fs::remove_file(&partial);
            Err(error)
        }
    }
}

/// Where [`CaptionMode::File`] writes the captions of the video at `out`, when
/// something is already there and writing would replace it.
#[must_use]
pub fn existing_caption_file(out: &Path) -> Option<PathBuf> {
    let path = out.with_extension("srt");
    // A broken link counts: writing would still replace it.
    (path != out && path.symlink_metadata().is_ok()).then_some(path)
}

/// Write `cues` as SubRip beside `out`. The video is already written, so a
/// problem here is a warning, not a failed export.
fn write_caption_file(out: &Path, cues: &[Cue], replace: bool, report: &mut ExportReport) {
    let older = || {
        existing_caption_file(out).map_or_else(String::new, |path| {
            format!("; an older {} is still beside the video", file_name(&path))
        })
    };
    if cues.is_empty() {
        report.warnings.push(format!(
            "no caption was shown, so no caption file was written{}",
            older()
        ));
        return;
    }
    let path = out.with_extension("srt");
    if path == out {
        report
            .warnings
            .push("the video is named .srt, so no caption file was written".to_owned());
        return;
    }
    match write_captions(&path, &to_srt(cues), replace) {
        Ok(()) => report.caption_file = Some(path),
        Err(error) if !replace && error.kind() == std::io::ErrorKind::AlreadyExists => {
            report.warnings.push(format!(
                "{} already exists and was left as it is, so no caption file was written",
                file_name(&path)
            ));
        }
        Err(error) => report.warnings.push(format!(
            "the caption file {} could not be written: {error}{}",
            path.display(),
            older()
        )),
    }
}

fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
}

/// Without `replace`, only a file that is not there is created, even when one
/// appeared while the video was being made.
fn write_captions(path: &Path, text: &str, replace: bool) -> std::io::Result<()> {
    if !replace {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        return std::io::Write::write_all(&mut file, text.as_bytes()).inspect_err(|_| {
            let _ = std::fs::remove_file(path);
        });
    }
    let partial = partial_path(path);
    std::fs::write(&partial, text)
        .and_then(|()| replace_file(&partial, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })
}

/// `video.mp4` becomes `video.partial.mp4`, keeping the extension last.
pub(crate) fn partial_path(out: &Path) -> std::path::PathBuf {
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("export");
    let name = match out.extension().and_then(|e| e.to_str()) {
        Some(ext) => format!("{stem}.partial.{ext}"),
        None => format!("{stem}.partial"),
    };
    out.with_file_name(name)
}

/// Move `from` over `to`, replacing a file that is already there.
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Some platforms refuse to rename over an existing file.
    let _ = std::fs::remove_file(to);
    std::fs::rename(from, to)
}

fn checked_width(width: u32) -> Result<u32, ExportError> {
    if !(16..=4096).contains(&width) {
        return Err(ExportError::Render(format!(
            "export width {width} is outside 16..=4096"
        )));
    }
    Ok((width & !1).max(16))
}

/// The height of the pictures the renderer makes for a `width`-wide frame,
/// rounded down to an even number as the encoder needs. It uses the renderer's
/// own arithmetic, so the two never disagree.
pub(crate) fn frame_height(course: &Course, width: u32) -> Result<u32, ExportError> {
    let slide_w = course.slide_size.w as f32;
    let slide_h = course.slide_size.h as f32;
    if !slide_w.is_finite() || !slide_h.is_finite() || slide_w <= 0.0 || slide_h <= 0.0 {
        return Err(ExportError::Render(format!(
            "invalid course slide size {}x{}",
            course.slide_size.w, course.slide_size.h
        )));
    }
    let rendered = ((width as f32 * slide_h / slide_w).round() as u32)
        .clamp(MIN_RENDER_WIDTH, MAX_RENDER_WIDTH);
    Ok(rendered & !1)
}

/// The pixels of `image` without its last row when the height is odd, so the
/// frame matches the even height the encoder was opened with.
pub(crate) fn even_rows(image: &coursecraft_render::RgbaImage) -> &[u8] {
    let rows = (image.height & !1) as usize;
    let len = rows.saturating_mul(image.width as usize).saturating_mul(4);
    image.pixels.get(..len).unwrap_or(&image.pixels)
}

fn encoder(error: coursecraft_video::VideoError) -> ExportError {
    ExportError::Encoder(error.to_string())
}

/// Whether `t_ms` is past the configured export limit.
pub(crate) fn exceeds_max_total(t_ms: u64, max_total_ms: u64) -> bool {
    t_ms > max_total_ms
}

/// Export clock time of frame `index`, in milliseconds.
pub(crate) fn frame_time_ms(index: u64, fps: u32) -> u64 {
    index
        .saturating_mul(1_000_000)
        .checked_div(u64::from(fps.max(1)))
        .unwrap_or(0)
        / 1000
}

fn run_export(
    course: &Course,
    media: &dyn ExportMedia,
    options: &Mp4Options,
    progress: &mut dyn FnMut(&ExportProgress) -> bool,
    writer: &mut Mp4Writer,
    width: u32,
    fps: u32,
) -> Result<(ExportReport, Vec<Cue>), ExportError> {
    let mut track = CaptionTrack::default();
    let branch = branch_slides(course);
    let mut exporter = Exporter::new(course, width)?;
    exporter.note_current_slide();
    let start = exporter.player.handle(&Input::Start);
    exporter.apply(&start, media, 0);
    exporter.note_current_slide();

    let mut t = 0u64;
    let mut index = 0u64;
    let mut frames = 0u64;
    let mut duration_ms: u64;
    loop {
        match options.captions {
            CaptionMode::None => {}
            CaptionMode::File => {
                let shown = exporter.caption_at(t, media);
                track.push(t, shown.as_ref().map(|(o, s)| (o.as_str(), s.as_str())));
            }
            CaptionMode::Burned => {
                exporter.burned_caption = exporter.caption_at(t, media).map(|(_, text)| text);
            }
        }
        exporter.render_and_write(t, width, media, writer)?;
        let next_t = frame_time_ms(index.saturating_add(1), fps);
        let audio_ended = exporter.mix_frame(t, next_t);
        writer
            .write_audio(exporter.mixer.samples(), t)
            .map_err(encoder)?;
        frames = frames.saturating_add(1);
        duration_ms = next_t;

        let slides = exporter.player.play_order().len();
        let report = ExportProgress {
            slide_index: exporter.player.state().slide,
            slide_total: slides,
            frames_written: frames,
            elapsed_ms: t,
        };
        if !progress(&report) {
            return Err(ExportError::Cancelled);
        }

        if exceeds_max_total(next_t, options.max_total_ms) {
            return Err(ExportError::TooLong);
        }
        let Some(step) = next_t.checked_sub(t).and_then(|ms| u32::try_from(ms).ok()) else {
            return Err(ExportError::Render(
                "export clock did not advance".to_string(),
            ));
        };
        t = next_t;
        index = index.saturating_add(1);
        exporter.advance_after_frame(step, audio_ended, media, t);
        // An exit or a restart ends the video here: no frame of the restarted start
        // slide, and no report line for it.
        if exporter.exit {
            break;
        }
        exporter.note_current_slide();
        if exporter.slide_finished(t, options.slide_tail_ms, media) {
            break;
        }
    }

    let (cues, track_full) = track.finish(duration_ms);
    let mut warnings = exporter.warnings;
    if exporter.caption_cut {
        warnings.push("a caption was too long to show whole, so it was cut".to_owned());
    }
    if track_full {
        warnings.push(
            "there were too many captions, so the caption file does not have them all".to_owned(),
        );
    }
    let report = ExportReport {
        duration_ms,
        frames,
        skipped_questions: exporter.skipped_questions,
        branch_slides: branch,
        warnings,
        caption_file: None,
    };
    Ok((report, cues))
}

/// Slides whose triggers would take the course off the linear path.
///
/// A `jump_to_slide` to `Next` is the linear path and does not count.
pub fn branch_slides(course: &Course) -> Vec<String> {
    let mut out = Vec::new();
    let slides = course
        .scenes
        .iter()
        .flat_map(|scene| scene.slides.iter())
        .chain(course.banks.iter().flat_map(|bank| bank.slides.iter()));
    for slide in slides {
        if has_branch_trigger(slide) && !out.contains(&slide.id) {
            out.push(slide.id.clone());
        }
    }
    out
}

fn has_branch_trigger(slide: &Slide) -> bool {
    slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.triggers.iter()))
        .any(|trigger| match &trigger.action {
            Action::JumpToSlide { target } => !matches!(target, SlideTarget::Next),
            _ => false,
        })
}

/// The exporter's live state: one player, the audio mix and video decoders.
pub(crate) struct Exporter<'a> {
    pub(crate) player: Player<'a>,
    mixer: AudioMixer,
    video: VideoPlayback,
    renderer: OffscreenRenderer,
    pub(crate) warnings: Vec<String>,
    skipped_questions: Vec<String>,
    slide_end_t: Option<u64>,
    slide_id: Option<String>,
    exit: bool,
    captions: CaptionStore,
    /// Drawn over the next frame.
    pub(crate) burned_caption: Option<String>,
    /// Whether a shown caption was cut to the limit.
    pub(crate) caption_cut: bool,
}

/// The installed-font provider of this machine, so exported frames draw the
/// faces the editor shows. Only faces the course's text asks for are loaded.
fn desktop_font_provider() -> Option<Arc<dyn coursecraft_render::SystemFontProvider>> {
    Some(Arc::new(
        coursecraft_render::IndexFontProvider::desktop().clone(),
    ))
}

impl<'a> Exporter<'a> {
    pub(crate) fn new(course: &'a Course, width: u32) -> Result<Self, ExportError> {
        Self::new_with_provider(course, width, desktop_font_provider())
    }

    /// Like [`Exporter::new`], with an installed-font provider (desktop only)
    /// for the frames, so the video draws the faces the editor shows.
    pub(crate) fn new_with_provider(
        course: &'a Course,
        width: u32,
        provider: Option<Arc<dyn coursecraft_render::SystemFontProvider>>,
    ) -> Result<Self, ExportError> {
        let player = Player::new(course).map_err(|issues| {
            ExportError::NotPlayable(
                issues
                    .into_iter()
                    .map(|issue| format!("{}: {}", issue.path, issue.message))
                    .collect(),
            )
        })?;
        Ok(Self {
            player,
            mixer: AudioMixer::new(),
            video: VideoPlayback::new(width),
            renderer: OffscreenRenderer::with_system_font_provider(provider),
            warnings: Vec::new(),
            skipped_questions: Vec::new(),
            slide_end_t: None,
            slide_id: None,
            exit: false,
            captions: CaptionStore::new(),
            burned_caption: None,
            caption_cut: false,
        })
    }

    /// Record the current slide when the exporter enters it.
    fn note_current_slide(&mut self) {
        let Some(slide) = self.player.current_slide() else {
            return;
        };
        if self.slide_id.as_deref() == Some(slide.id.as_str()) {
            return;
        }
        self.slide_id = Some(slide.id.clone());
        if slide.question.is_some() && !self.skipped_questions.contains(&slide.id) {
            self.skipped_questions.push(slide.id.clone());
        }
    }

    fn apply(&mut self, effects: &[Effect], media: &dyn ExportMedia, t: u64) {
        for effect in effects {
            match effect {
                Effect::Media { object, op } => match op {
                    MediaOp::Play => self.start_media(object, media, t),
                    MediaOp::Pause => {
                        self.mixer.pause(object, t);
                        self.video.pause(object, t);
                    }
                    MediaOp::Stop => {
                        self.mixer.end(object);
                        self.video.stop(object);
                    }
                },
                Effect::MediaSeek { object, ms } => {
                    self.mixer.seek(object, *ms, t);
                    self.video.seek(object, *ms, t);
                }
                // A restart would replay the course forever: the video ends there, as at exit.
                Effect::Exit | Effect::Restarted => self.exit = true,
                Effect::Warning { message } => self.warnings.push(message.clone()),
                _ => {}
            }
        }
    }

    /// Mix the sound of `[t, next_t)`, the background audio at the runtime's level.
    fn mix_frame(&mut self, t: u64, next_t: u64) -> Vec<String> {
        self.mixer.set_level(
            coursecraft_course::BACKGROUND_AUDIO_ID,
            self.player.background_level(),
        );
        self.mixer.mix_step(t, next_t)
    }

    fn start_media(&mut self, object: &str, media: &dyn ExportMedia, t: u64) {
        let Some((src, kind, volume)) = find_media_target(&self.player, object) else {
            return;
        };
        let clip = self
            .player
            .current_slide()
            .and_then(|slide| slide.object(object))
            .map(|(obj, _)| ClipPlay::of(&obj.kind))
            .unwrap_or_default();
        self.mixer.play_clip(
            object,
            &src,
            volume,
            t,
            media,
            &mut self.warnings,
            clip.clone(),
        );
        if kind == MediaKind::Video {
            self.video
                .play(object, &src, media, t, &mut self.warnings, &clip);
        }
    }

    /// Advance the runtime clock by `step` to `t`, report media times so cues
    /// up to each clip's end fire first, then deliver any untrimmed natural or
    /// trailing-cut `MediaEnded` notifications.
    fn advance_after_frame(
        &mut self,
        step: u32,
        audio_ended: Vec<String>,
        media: &dyn ExportMedia,
        t: u64,
    ) {
        let effects = self.player.handle(&Input::Tick { ms: step });
        self.apply(&effects, media, t);
        if self.exit {
            return;
        }
        self.report_failed_videos(media, t);
        if self.exit {
            return;
        }
        self.report_media_times(media, t, step);
        if self.exit {
            return;
        }
        self.finish_ended_media(audio_ended, media, t, step);
    }

    fn report_failed_videos(&mut self, media: &dyn ExportMedia, t: u64) {
        for object in self.video.take_failed() {
            let effects = self.player.handle(&Input::MediaFailed { object });
            self.apply(&effects, media, t);
            if self.exit {
                return;
            }
        }
    }

    fn finish_ended_media(
        &mut self,
        mut ended: Vec<String>,
        media: &dyn ExportMedia,
        t: u64,
        step: u32,
    ) {
        for object in self.video.take_ended_at(t) {
            if !ended.contains(&object) {
                ended.push(object);
            }
        }
        for object in ended {
            if !self.player.is_media_playing(&object) {
                continue;
            }
            let effects = self.player.handle(&Input::MediaEnded {
                object: object.clone(),
                since_ms: Some(u64::from(step)),
                duration_ms: self.video.duration_ms(&object),
            });
            self.apply(&effects, media, t);
            if !self.player.is_media_playing(&object) {
                self.video.mark_ended(&object, t);
            }
            if self.exit {
                break;
            }
            self.note_current_slide();
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_test_audio(&mut self, src: &str, samples: Vec<i16>) {
        self.mixer.insert_test_audio(src, samples);
    }

    #[cfg(test)]
    pub(crate) fn start_for_test(&mut self, media: &dyn ExportMedia) {
        self.note_current_slide();
        let start = self.player.handle(&Input::Start);
        self.apply(&start, media, 0);
        self.note_current_slide();
    }

    #[cfg(test)]
    pub(crate) fn step_for_test(&mut self, t: u64, next_t: u64, media: &dyn ExportMedia) {
        self.video.update(t, &mut self.warnings);
        let audio_ended = self.mix_frame(t, next_t);
        let step = u32::try_from(next_t.saturating_sub(t)).unwrap_or(u32::MAX);
        self.advance_after_frame(step, audio_ended, media, next_t);
        self.note_current_slide();
    }

    fn report_media_times(&mut self, media: &dyn ExportMedia, t: u64, step: u32) {
        let Some(slide) = self.player.current_slide() else {
            return;
        };
        let watch_guard =
            self.player.next_rule() == coursecraft_course::NextRequirement::VideosWatched;
        for object in tracked_media_ids(slide, watch_guard) {
            if !self.player.is_media_playing(&object) {
                continue;
            }
            let position = self
                .mixer
                .position_ms(&object, t)
                .or_else(|| self.video.position_ms(&object, t))
                .or_else(|| self.mixer.ended_position_ms(&object));
            let Some(ms) = position else {
                continue;
            };
            let duration_ms = self.video.duration_ms(&object);
            let effects = self.player.handle(&Input::MediaTime {
                object,
                at_ms: ms as f64,
                duration_ms,
                since_ms: Some(u64::from(step)),
            });
            self.apply(&effects, media, t);
            if self.exit {
                return;
            }
        }
    }

    /// The caption the player would show at `t`, with the clip it belongs to:
    /// a playing or paused clip with a cue at its current position, a video
    /// before an audio, else the first in slide order.
    pub(crate) fn caption_at(
        &mut self,
        t: u64,
        media: &dyn ExportMedia,
    ) -> Option<(String, String)> {
        let slide = self.player.current_slide()?;
        let window = self.player.video_window_object();
        let source = ExportMediaSource {
            media,
            video_frames: self.video.frames(),
        };
        let mut chosen: Option<(String, String)> = None;
        for object in slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|layer| layer.objects.iter()))
        {
            let is_video = matches!(object.kind, ObjectKind::Video { .. });
            let Some(path) = object.kind.captions_in(None) else {
                continue;
            };
            let id = object.id.as_str();
            if window.is_some_and(|open| open != id)
                || !(self.player.is_media_playing(id) || self.player.is_media_paused(id))
            {
                continue;
            }
            // File time, as the caption file has it: trims and removed parts
            // are already behind the position.
            let Some(position) = self
                .mixer
                .position_ms(id, t)
                .or_else(|| self.video.position_ms(id, t))
            else {
                continue;
            };
            let Some(text) = self
                .captions
                .text_at(path, Some(&source), position)
                .filter(|text| !text.is_empty())
            else {
                continue;
            };
            if is_video {
                chosen = Some((id.to_owned(), text));
                break;
            }
            if chosen.is_none() {
                chosen = Some((id.to_owned(), text));
            }
        }
        let (id, text) = chosen?;
        let (text, cut) = cap_shown(text);
        self.caption_cut |= cut;
        Some((id, text))
    }

    fn render_and_write(
        &mut self,
        t: u64,
        width: u32,
        media: &dyn ExportMedia,
        writer: &mut Mp4Writer,
    ) -> Result<(), ExportError> {
        let image = self.render_frame(t, width, media)?;
        writer.write_frame(even_rows(image), t).map_err(encoder)
    }

    pub(crate) fn render_frame(
        &mut self,
        t: u64,
        width: u32,
        media: &dyn ExportMedia,
    ) -> Result<&coursecraft_render::RgbaImage, ExportError> {
        self.video.update(t, &mut self.warnings);
        let source = ExportMediaSource {
            media,
            video_frames: self.video.frames(),
        };
        let time = t as f64 / 1000.0;
        self.renderer
            .render_player_captioned(
                &self.player,
                width,
                &[],
                &source,
                Some(time),
                self.burned_caption.as_deref(),
            )
            .map_err(|error| ExportError::Render(error.to_string()))
    }

    /// Press Next once the slide's base clock ended and the tail passed.
    ///
    /// When `Input::Next` is blocked by hidden or locked player navigation
    /// (`show_nav`, `show_bar`, or `next_requires`), or when a trigger answers the
    /// button (`player_button_pressed`: the film is not a press), advances linearly with
    /// [`Player::advance_next_unrestricted`] so export continues through all
    /// slides. Returns `true` when the export must stop (the last slide, an
    /// open lightbox, or a jump that did not move).
    pub(crate) fn slide_finished(&mut self, t: u64, tail_ms: u32, media: &dyn ExportMedia) -> bool {
        let Some(slide) = self.player.current_slide() else {
            return true;
        };
        let ended =
            self.player.state().base.ended || self.player.state().base.ms >= slide.duration_ms;
        if !ended {
            self.slide_end_t = None;
            return false;
        }
        let start = self.slide_end_t.unwrap_or(t);
        self.slide_end_t = Some(start);
        if t.saturating_sub(start) < u64::from(tail_ms) {
            return false;
        }
        let before = self.player.state().slide;
        // Nobody presses a button here: triggers on Next do not run and cannot hold
        // the film on a slide.
        let effects = if self
            .player
            .player_button_listens(coursecraft_course::PlayerButton::Next)
        {
            Vec::new()
        } else {
            self.player.handle(&Input::Next)
        };
        if self.player.state().slide == before
            && !self.player.state().exited
            && before.saturating_add(1) < self.player.play_order().len()
            && !self.player.lightbox_open()
            && effects
                .iter()
                .all(|effect| matches!(effect, Effect::Warning { .. }))
        {
            let effects = self.player.advance_next_unrestricted();
            self.apply(&effects, media, t);
        } else {
            self.apply(&effects, media, t);
        }
        self.slide_end_t = None;
        if self.exit || self.player.state().slide == before {
            return true;
        }
        self.note_current_slide();
        false
    }
}

/// Media objects whose cues, trim end, removed parts, or video-watch guard
/// need the runtime's clock (the runtime seeks over a removed part; the mixer
/// and video track then follow exactly).
pub(crate) fn tracked_media_ids(slide: &Slide, watch_guard: bool) -> Vec<String> {
    slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.objects.iter()))
        .filter(|object| match &object.kind {
            ObjectKind::Audio { .. } | ObjectKind::Video { .. }
                if coursecraft_logic::watches_media_time(slide, &object.id) =>
            {
                true
            }
            ObjectKind::Video {
                cues, trim, cuts, ..
            } => {
                watch_guard
                    || !cues.is_empty()
                    || trim.as_ref().is_some_and(|trim| trim.end_ms.is_some())
                    || !ClipMap::new(*trim, cuts, None).is_plain()
            }
            ObjectKind::Audio { trim, cuts, .. } => {
                trim.as_ref().is_some_and(|trim| trim.end_ms.is_some())
                    || !ClipMap::new(*trim, cuts, None).is_plain()
            }
            _ => false,
        })
        .map(|object| object.id.clone())
        .collect()
}

/// Byte source merging export media with the frames decoded this frame.
struct ExportMediaSource<'a> {
    media: &'a dyn ExportMedia,
    video_frames: &'a HashMap<String, Arc<VideoFrame>>,
}

impl MediaSource for ExportMediaSource<'_> {
    fn get(&self, src: &str) -> MediaFetch {
        match self.media.bytes(src) {
            Some(bytes) => MediaFetch::Ready(bytes),
            None => MediaFetch::Missing,
        }
    }

    fn video_frame(&self, object: &str) -> Option<Arc<VideoFrame>> {
        self.video_frames.get(object).map(Arc::clone)
    }
}

/// One open video decoder and where its media clock currently is.
struct VideoState {
    src: String,
    _temp: tempfile::NamedTempFile,
    file: VideoFile,
    start_t: u64,
    offset_ms: u64,
    paused_ms: u64,
    playing: bool,
    /// The clip ran out: playing it again starts from its beginning.
    finished: bool,
    last: Option<Arc<VideoFrame>>,
    warned: bool,
    /// The clip's time map: the export clock advances in clip time, so the
    /// frame shown at `t` is the kept frame at that clip position and a
    /// removed part contributes no frame at all.
    map: ClipMap,
    /// True when the clip has an explicit `trim.end_ms` the decoded file
    /// reaches, so the runtime's own `ClipMap` governs ending via
    /// `Input::MediaTime`.
    trim_end_managed: bool,
}

impl VideoState {
    fn current_ms(&self, t: u64) -> u64 {
        if self.playing {
            let elapsed = t.saturating_sub(self.start_t);
            let clip_start = self
                .map
                .file_to_clip_snapped_ms(self.offset_ms)
                .unwrap_or(0);
            self.map
                .clip_to_file_ms(clip_start.saturating_add(elapsed))
                .or_else(|| self.map.effective_end_ms())
                .unwrap_or(self.offset_ms)
        } else {
            self.paused_ms
        }
    }

    fn reached_end_at(&self, t: u64) -> bool {
        if !self.playing {
            return false;
        }
        let Some(clip_len) = self.map.clip_length_ms() else {
            return false;
        };
        let elapsed = t.saturating_sub(self.start_t);
        let clip_start = self
            .map
            .file_to_clip_snapped_ms(self.offset_ms)
            .unwrap_or(0);
        clip_start.saturating_add(elapsed) >= clip_len
    }

    /// File timestamp to decode at `t`, or `None` once the clip reached its
    /// effective end so removed frames at or after a trailing cut are never
    /// decoded.
    fn decode_time_ms(&self, t: u64) -> Option<u64> {
        if !self.playing || self.reached_end_at(t) {
            return None;
        }
        let ms = self.current_ms(t);
        match self.map.effective_end_ms() {
            Some(end) if end > 0 => Some(ms.min(end.saturating_sub(1))),
            Some(_) => None,
            None => Some(ms),
        }
    }
}

/// Video decoders for the objects currently playing, keyed by object id.
pub(crate) struct VideoPlayback {
    width: u32,
    states: HashMap<String, VideoState>,
    frames: HashMap<String, Arc<VideoFrame>>,
    failed: Vec<String>,
}

impl VideoPlayback {
    pub(crate) fn new(width: u32) -> Self {
        Self {
            width,
            states: HashMap::new(),
            frames: HashMap::new(),
            failed: Vec::new(),
        }
    }

    pub(crate) fn take_failed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.failed)
    }

    pub(crate) fn duration_ms(&self, object: &str) -> Option<u64> {
        let dur = self.states.get(object)?.file.duration_ms();
        (dur > 0).then_some(dur)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn play(
        &mut self,
        object: &str,
        src: &str,
        media: &dyn ExportMedia,
        t: u64,
        warnings: &mut Vec<String>,
        clip: &ClipPlay,
    ) {
        if let Some(state) = self.states.get_mut(object)
            && state.src == src
        {
            if state.playing {
                state.offset_ms = 0;
                state.paused_ms = 0;
            } else {
                // A clip that ran out starts again; a paused one goes on.
                state.offset_ms = if state.finished { 0 } else { state.paused_ms };
            }
            state.finished = false;
            state.start_t = t;
            state.playing = true;
            let dur = state.file.duration_ms();
            state.map = clip.map(dur);
            state.trim_end_managed = crate::audio_mix::trim_end_is_managed(clip.trim, dur);
            return;
        }
        self.stop(object);
        let Some(bytes) = media.bytes(src) else {
            warnings.push(format!("video {src} is missing; showing its poster"));
            self.failed.push(object.to_owned());
            return;
        };
        if bytes.is_empty() {
            warnings.push(format!("video {src} is empty; showing its poster"));
            self.failed.push(object.to_owned());
            return;
        }
        let suffix = crate::audio_mix::temp_suffix(src);
        let Ok(mut temp) = tempfile::Builder::new().suffix(&suffix).tempfile() else {
            warnings.push(format!("video {src} could not be prepared"));
            self.failed.push(object.to_owned());
            return;
        };
        if temp.write_all(&bytes).is_err() {
            warnings.push(format!("video {src} could not be written"));
            self.failed.push(object.to_owned());
            return;
        }
        let Ok(mut file) = VideoFile::open(temp.path()) else {
            warnings.push(format!("video {src} could not be opened"));
            self.failed.push(object.to_owned());
            return;
        };
        file.set_max_width(self.width);
        let dur = file.duration_ms();
        let trim_end_managed = crate::audio_mix::trim_end_is_managed(clip.trim, dur);
        let map = clip.map(dur);
        self.states.insert(
            object.to_owned(),
            VideoState {
                src: src.to_owned(),
                _temp: temp,
                file,
                start_t: t,
                offset_ms: 0,
                paused_ms: 0,
                playing: true,
                finished: false,
                last: None,
                warned: false,
                map,
                trim_end_managed,
            },
        );
    }

    fn pause(&mut self, object: &str, t: u64) {
        if let Some(state) = self.states.get_mut(object)
            && state.playing
        {
            state.paused_ms = state.current_ms(t);
            state.playing = false;
        }
    }

    fn stop(&mut self, object: &str) {
        self.states.remove(object);
        self.frames.remove(object);
    }

    fn seek(&mut self, object: &str, ms: u64, t: u64) {
        if let Some(state) = self.states.get_mut(object) {
            state.offset_ms = ms;
            state.paused_ms = ms;
            state.finished = false;
            state.start_t = t;
        }
    }

    fn position_ms(&self, object: &str, t: u64) -> Option<u64> {
        self.states.get(object).map(|state| state.current_ms(t))
    }

    pub(crate) fn take_ended_at(&mut self, t: u64) -> Vec<String> {
        let mut ended = Vec::new();
        for (object, state) in &mut self.states {
            if !state.trim_end_managed && state.reached_end_at(t) {
                state.paused_ms = state.current_ms(t);
                state.playing = false;
                state.finished = true;
                ended.push(object.clone());
            }
        }
        ended
    }

    fn mark_ended(&mut self, object: &str, t: u64) {
        if let Some(state) = self.states.get_mut(object) {
            state.paused_ms = state.current_ms(t);
            state.playing = false;
        }
    }

    #[cfg(test)]
    pub(crate) fn decode_time_ms_for_test(&self, object: &str, t: u64) -> Option<u64> {
        self.states
            .get(object)
            .and_then(|state| state.decode_time_ms(t))
    }

    pub(crate) fn update(&mut self, t: u64, warnings: &mut Vec<String>) {
        for (object, state) in &mut self.states {
            if state.warned {
                if let Some(last) = &state.last {
                    self.frames.insert(object.clone(), Arc::clone(last));
                }
                continue;
            }
            let Some(ms) = state.decode_time_ms(t) else {
                if let Some(last) = &state.last {
                    self.frames.insert(object.clone(), Arc::clone(last));
                }
                continue;
            };
            match state.file.frame_at(ms) {
                Ok(Some(frame)) => {
                    let frame = match &state.last {
                        Some(prev)
                            if prev.pts_ms == frame.pts_ms
                                && prev.width == frame.width
                                && prev.height == frame.height =>
                        {
                            Arc::clone(prev)
                        }
                        _ => Arc::new(VideoFrame {
                            pts_ms: frame.pts_ms,
                            width: frame.width,
                            height: frame.height,
                            rgba: frame.rgba,
                        }),
                    };
                    self.frames.insert(object.clone(), Arc::clone(&frame));
                    state.last = Some(frame);
                }
                Ok(None) => {}
                Err(error) => {
                    warnings.push(format!(
                        "video {object} could not be decoded at {ms} ms: {error}"
                    ));
                    state.warned = true;
                }
            }
        }
    }

    pub(crate) fn frames(&self) -> &HashMap<String, Arc<VideoFrame>> {
        &self.frames
    }
}
