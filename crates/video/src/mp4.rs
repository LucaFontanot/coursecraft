//! MP4 writing: H.264 video from RGBA frames and AAC-LC audio from 16-bit PCM, encoded with
//! craft-video's and craft-audio's encoders and muxed with craft-media's progressive MP4 writer
//! (faststart, so the file plays while it downloads).

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

use craft_audio::aac;
use craft_media::isobmff::{
    AvcConfig, Brand, Mp4Writer as Muxer, SampleEntry, TrackConfig, WriteSample, WriterOptions,
};
use craft_video::h264;

use crate::VideoError;
use crate::yuv::rgba_to_i420;

/// Media timescale of the video track: milliseconds, the unit frames arrive in.
const VIDEO_TIMESCALE: u32 = 1000;
/// AAC bit rate per channel.
const AAC_BPS_PER_CHANNEL: u32 = 96_000;
/// The largest silence filled into an audio gap, in milliseconds.
const MAX_GAP_MS: u64 = 10 * 60 * 1000;

/// Audio track settings for an MP4 export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSettings {
    /// Sample rate in Hz (48000 from the exporter).
    pub sample_rate: u32,
    /// Channel count (2 from the exporter).
    pub channels: u16,
}

/// Settings for writing an MP4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mp4Settings {
    /// Video width in pixels; even and 16..=4096.
    pub width: u32,
    /// Video height in pixels; even and 16..=4096.
    pub height: u32,
    /// Frames per second; 1..=60.
    pub fps: u32,
    /// Optional AAC audio track.
    pub audio: Option<AudioSettings>,
    /// Average video bitrate in bits per second; 0 picks a default.
    pub video_bitrate_bps: u32,
}

impl Mp4Settings {
    fn normalised(self) -> Result<Self, VideoError> {
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return Err(VideoError(format!(
                "video size {}x{} must be even",
                self.width, self.height
            )));
        }
        if !(16..=4096).contains(&self.width) || !(16..=4096).contains(&self.height) {
            return Err(VideoError(format!(
                "video size {}x{} outside 16..=4096",
                self.width, self.height
            )));
        }
        if !(1..=60).contains(&self.fps) {
            return Err(VideoError(format!("fps {} outside 1..=60", self.fps)));
        }
        if let Some(audio) = self.audio {
            if !(8000..=96_000).contains(&audio.sample_rate) {
                return Err(VideoError(format!(
                    "audio rate {} outside 8000..=96000",
                    audio.sample_rate
                )));
            }
            if !(1..=2).contains(&audio.channels) {
                return Err(VideoError(format!(
                    "audio channels {} outside 1..=2",
                    audio.channels
                )));
            }
        }
        let default_bitrate = u64::from(self.width)
            .saturating_mul(u64::from(self.height))
            .saturating_mul(4)
            .min(20_000_000) as u32;
        let bitrate = if self.video_bitrate_bps == 0 {
            default_bitrate.max(1_000_000)
        } else {
            self.video_bitrate_bps.clamp(1_000_000, 20_000_000)
        };
        Ok(Self {
            video_bitrate_bps: bitrate,
            ..self
        })
    }
}

fn err(e: impl std::fmt::Display) -> VideoError {
    VideoError(e.to_string())
}

/// The AAC track being written: input frames are buffered into planar blocks.
struct Audio {
    encoder: aac::Encoder,
    track: usize,
    /// Frames handed to the encoder so far.
    frames_in: u64,
    /// Ticks (frames) of the samples written so far.
    frames_out: u64,
    priming: u32,
}

/// Writes H.264 video and AAC audio to an MP4.
///
/// `Drop` without [`Self::finish`] cancels the output and deletes the
/// partial file.
pub struct Mp4Writer {
    path: PathBuf,
    settings: Mp4Settings,
    frame_len: usize,
    muxer: Option<Muxer<File>>,
    encoder: h264::Encoder,
    video_track: usize,
    audio: Option<Audio>,
    /// The last video packet, held until the next one gives its duration: (data, pts, sync).
    held_video: Option<(Vec<u8>, i64, bool)>,
    last_video_pts: Option<u64>,
    last_audio_pts: Option<u64>,
    finished: bool,
}

impl std::fmt::Debug for Mp4Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mp4Writer")
            .field("path", &self.path)
            .field("frame_len", &self.frame_len)
            .field("audio", &self.settings.audio)
            .field("finished", &self.finished)
            .finish()
    }
}

impl Mp4Writer {
    /// Create an MP4 at `path`. The file must not already exist.
    pub fn create(path: &Path, settings: Mp4Settings) -> Result<Self, VideoError> {
        let settings = settings.normalised()?;
        let frame_len = (settings.width as usize)
            .saturating_mul(settings.height as usize)
            .saturating_mul(4);

        let mut config = h264::EncoderConfig::new(settings.width, settings.height, settings.fps, 1);
        config.profile = h264::Profile::High;
        config.preset = h264::Preset::Balanced;
        let kbps = settings.video_bitrate_bps / 1000;
        config.rate = h264::RateControl::Vbr {
            target_kbps: kbps,
            max_kbps: kbps.saturating_mul(2),
        };
        config.bframes = 0;
        config.keyint = settings.fps.saturating_mul(2);
        config.format = h264::PacketFormat::LengthPrefixed;
        config.color = h264::ColorConfig {
            primaries: 1,
            transfer: 1,
            matrix: 1,
            full_range: false,
        };
        config.writer = "CourseCraft".to_string();
        let encoder = h264::Encoder::new(config).map_err(err)?;
        let avc = AvcConfig::parse(&encoder.avcc()).map_err(err)?;

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| VideoError(format!("{}: {e}", path.display())))?;
        let mut writer = Self {
            path: path.to_path_buf(),
            settings,
            frame_len,
            muxer: None,
            encoder,
            video_track: 0,
            audio: None,
            held_video: None,
            last_video_pts: None,
            last_audio_pts: None,
            finished: false,
        };
        // From here `Drop` deletes the file if setting up fails.
        let mut muxer = Muxer::new(file, WriterOptions::new(Brand::Mp4)).map_err(err)?;
        let entry = SampleEntry::avc(avc, settings.width as u16, settings.height as u16);
        writer.video_track = muxer
            .add_track(TrackConfig::new(entry, VIDEO_TIMESCALE))
            .map_err(err)?;
        if let Some(audio) = settings.audio {
            let bps = AAC_BPS_PER_CHANNEL.saturating_mul(u32::from(audio.channels));
            let cfg = aac::EncoderConfig::cbr(audio.sample_rate, usize::from(audio.channels), bps);
            let encoder = aac::Encoder::new(cfg).map_err(err)?;
            let entry = SampleEntry::aac(
                encoder.audio_specific_config(),
                u32::from(audio.channels),
                audio.sample_rate,
            );
            let priming = encoder.priming_samples();
            let mut config = TrackConfig::new(entry, audio.sample_rate);
            config.media_start = Some(i64::from(priming));
            let track = muxer.add_track(config).map_err(err)?;
            writer.audio = Some(Audio {
                encoder,
                track,
                frames_in: 0,
                frames_out: 0,
                priming,
            });
        }
        writer.muxer = Some(muxer);
        Ok(writer)
    }

    fn muxer(&mut self) -> Result<&mut Muxer<File>, VideoError> {
        self.muxer
            .as_mut()
            .ok_or_else(|| VideoError("no writer".to_string()))
    }

    /// Append one RGBA frame. `rgba` is `width * height * 4` bytes and
    /// `pts_ms` must be strictly increasing.
    pub fn write_frame(&mut self, rgba: &[u8], pts_ms: u64) -> Result<(), VideoError> {
        if self.finished {
            return Err(VideoError("writer is already finished".to_string()));
        }
        if rgba.len() != self.frame_len {
            return Err(VideoError(format!(
                "frame is {} bytes, expected {}",
                rgba.len(),
                self.frame_len
            )));
        }
        if self.last_video_pts.is_some_and(|last| pts_ms <= last) {
            return Err(VideoError(format!(
                "frame pts {pts_ms} is not after the previous frame"
            )));
        }
        let (w, h) = (self.settings.width as usize, self.settings.height as usize);
        let (y, u, v) = rgba_to_i420(rgba, w, h);
        let frame = h264::YuvFrame {
            y: &y,
            u: &u,
            v: &v,
            y_stride: w,
            uv_stride: w / 2,
        };
        let pts = i64::try_from(pts_ms).map_err(err)?;
        let packets = self.encoder.encode(&frame, pts).map_err(err)?;
        self.last_video_pts = Some(pts_ms);
        for p in packets {
            self.video_packet(p.data, p.pts, p.keyframe)?;
        }
        Ok(())
    }

    /// Write the held packet now that the next one's pts gives its duration, and hold this one.
    fn video_packet(&mut self, data: Vec<u8>, pts: i64, sync: bool) -> Result<(), VideoError> {
        if let Some((held, held_pts, held_sync)) = self.held_video.take() {
            let duration = u32::try_from(pts.saturating_sub(held_pts).max(1)).unwrap_or(u32::MAX);
            self.write_video(&held, duration, held_sync)?;
        }
        self.held_video = Some((data, pts, sync));
        Ok(())
    }

    fn write_video(&mut self, data: &[u8], duration: u32, sync: bool) -> Result<(), VideoError> {
        let track = self.video_track;
        let sample = WriteSample {
            data,
            duration,
            composition_offset: 0,
            is_sync: sync,
        };
        self.muxer()?.write_sample(track, sample).map_err(err)
    }

    /// Append interleaved 16-bit PCM at the settings' rate and channels.
    /// `pts_ms` must be strictly increasing; a gap before it is filled with silence.
    pub fn write_audio(&mut self, samples: &[i16], pts_ms: u64) -> Result<(), VideoError> {
        let Some(settings) = self.settings.audio else {
            return Err(VideoError("no audio track".to_string()));
        };
        if self.finished {
            return Err(VideoError("writer is already finished".to_string()));
        }
        let channels = usize::from(settings.channels);
        if samples.is_empty() || !samples.len().is_multiple_of(channels) {
            return Err(VideoError(format!(
                "audio has {} samples, not a whole number of {channels}-channel frames",
                samples.len()
            )));
        }
        if self.last_audio_pts.is_some_and(|last| pts_ms <= last) {
            return Err(VideoError(format!(
                "audio pts {pts_ms} is not after the previous block"
            )));
        }
        self.last_audio_pts = Some(pts_ms);
        let rate = u64::from(settings.sample_rate);
        let start = pts_ms.saturating_mul(rate) / 1000;
        let frames_in = self.audio.as_ref().map_or(0, |a| a.frames_in);
        let gap = start
            .saturating_sub(frames_in)
            .min(MAX_GAP_MS.saturating_mul(rate) / 1000);
        let mut planar: Vec<Vec<f32>> =
            vec![vec![0.0; usize::try_from(gap).unwrap_or(0)]; channels];
        for frame in samples.chunks_exact(channels) {
            for (ch, s) in planar.iter_mut().zip(frame) {
                ch.push(f32::from(*s) / 32768.0);
            }
        }
        self.encode_audio(&planar)
    }

    fn encode_audio(&mut self, planar: &[Vec<f32>]) -> Result<(), VideoError> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        let slices: Vec<&[f32]> = planar.iter().map(Vec::as_slice).collect();
        let frames = slices.first().map_or(0, |s| s.len());
        let units = audio.encoder.encode(&slices);
        audio.frames_in += frames as u64;
        self.write_audio_units(units, false)
    }

    /// Write AAC access units of 1024 frames; the last unit of the stream ends with the input.
    fn write_audio_units(&mut self, units: Vec<Vec<u8>>, last: bool) -> Result<(), VideoError> {
        let count = units.len();
        for (i, unit) in units.into_iter().enumerate() {
            let Some(audio) = self.audio.as_mut() else {
                return Ok(());
            };
            let mut duration = 1024u64;
            if last && i + 1 == count {
                let total = u64::from(audio.priming) + audio.frames_in;
                duration = total.saturating_sub(audio.frames_out).clamp(1, 1024);
            }
            audio.frames_out += duration;
            let track = audio.track;
            let sample = WriteSample {
                data: &unit,
                duration: duration as u32,
                composition_offset: 0,
                is_sync: true,
            };
            self.muxer()?.write_sample(track, sample).map_err(err)?;
        }
        Ok(())
    }

    /// Finish the file. Without this, `Drop` cancels and deletes it.
    pub fn finish(mut self) -> Result<(), VideoError> {
        let result = self.finish_inner();
        if result.is_ok() {
            self.finished = true;
        }
        result
    }

    fn finish_inner(&mut self) -> Result<(), VideoError> {
        if self.finished {
            return Err(VideoError("writer is already finished".to_string()));
        }
        for p in self.encoder.flush() {
            self.video_packet(p.data, p.pts, p.keyframe)?;
        }
        if let Some((held, _, sync)) = self.held_video.take() {
            let duration = (VIDEO_TIMESCALE / self.settings.fps.max(1)).max(1);
            self.write_video(&held, duration, sync)?;
        }
        if let Some(audio) = self.audio.as_mut() {
            let units = audio.encoder.flush();
            self.write_audio_units(units, true)?;
        }
        let muxer = self
            .muxer
            .take()
            .ok_or_else(|| VideoError("no writer".to_string()))?;
        let file = muxer.finish_faststart().map_err(err)?;
        file.sync_all().map_err(err)
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.muxer = None;
        let _ = std::fs::remove_file(&self.path);
    }
}
