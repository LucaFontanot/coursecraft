# Output quality on craft-libs codecs — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Publish re-encodes pictures, audio and video by course presets/settings, on pure-Rust craft-libs codecs, which also replace rodio/symphonia decoding and direct `image` crate use.

**Architecture:** New `coursecraft-codecs` crate (L1 standalone, wasm-safe) does picture and audio re-encoding; `coursecraft-video` (native) gains `transcode`. Publish asks a `MediaTranscoder` per media file, renames on format change and rewrites `src` in the packaged `course.json`. Settings live in `PublishSettings.output`.

**Tech Stack:** Rust 2024; craft-audio, craft-image-codecs, craft-video, craft-media at craft-libs rev `36634c0` (codec crates only; craft-ui and the others stay at `63196e6`).

**Spec:** `docs/superpowers/specs/2026-11-30-output-quality-codecs-design.md`

## Global Constraints

- No `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!` outside tests; crate roots carry the `#![deny(clippy::unwrap_used, …)]` block; input-derived numbers are hostile.
- L0–L5 build for `wasm32-unknown-unknown` (`cargo xtask wasm`); video transcode is `cfg(not(target_arch = "wasm32"))`.
- New crate registered in `xtask/src/main.rs` `LAYERS` (`("codecs", 1, true)`) and `WASM_CRATES`.
- Every user-facing string through `tl!`. Product name **CourseCraft**.
- Each task ends green on `cargo xtask ci`; commit per task with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Default preset for new courses: **High**; courses with no `output` stay **Original**.

## Review Focus

- Picture with alpha under a JPEG setting → shipped as WebP (or PNG when WebP is not chosen anywhere): `alpha_picture_never_becomes_jpeg`.
- Re-encode larger than the source → original bytes and original `src` ship: `larger_result_keeps_original`.
- Two sources mapping to the same new name (`a.png`, `a.jpg` → `a.jpg`) → distinct names: `renamed_sources_never_collide`.
- Corrupt/undecodable media → original bytes ship, publish does not fail: `undecodable_media_ships_as_is`.
- Same media used by a Resource and a slide picture → Resource keeps its bytes, slide gets re-encoded copy under the new name: `resource_shared_with_picture_keeps_bytes`.

---

### Task 1: Bump codec crates, add craft-image-codecs

**Files:** Modify `Cargo.toml` (workspace deps `craft-media`, `craft-video`, `craft-audio` → rev `36634c0…`; add `craft-image-codecs` same rev; craft-audio features `["decode", "aac-encode", "mp3-encode", "opus-encode"]`; craft-media add `"ogg"`), `Cargo.lock`.

- [ ] `cargo build --workspace` and `cargo xtask wasm` pass; fix API drift in `crates/video` only.
- [ ] Commit "Move codec crates to craft-libs 36634c0".

### Task 2: `coursecraft-codecs` crate — settings types and presets

**Files:** Create `crates/codecs/{Cargo.toml,src/lib.rs,src/settings.rs,src/tests.rs}`; modify `xtask/src/main.rs`, workspace `Cargo.toml`.

**Produces** (serde, `deny_unknown_fields`, snake_case):
- `enum Preset { Original, High, Standard, Light, Custom }`
- `enum PictureCodec { Original, Jpeg, Webp, Png }`, `struct PictureSettings { codec, quality: u8, max_side: MaxSide }`, `enum MaxSide { Original, SlideTimes(u8) }`
- `enum VideoCodec { Original, H264, Vp9, Av1 }`, `enum VideoQuality { Low, Medium, High }`, `struct VideoSettings { codec, quality, max_height: Option<u32> }`
- `enum AudioCodec { Original, Aac, Mp3, Opus }`, `enum Channels { Keep, MonoWhenVoice, Mono }`, `struct AudioSettings { codec, bitrate_kbps: u32, channels, sample_rate: Option<u32> }`
- `struct OutputQuality { preset, pictures, video, audio }` with `OutputQuality::preset(p: Preset) -> Self` and `fn matched_preset(&self) -> Preset`.

- [ ] Tests `presets_match_spec_table` (High = JPEG 90/2×, H264 High 1080, AAC 160 Keep; Standard = JPEG 80/2×, H264 Medium 720, AAC 96 MonoWhenVoice; Light = Webp 70/1×, H264 Low 540, AAC 64 Mono 32000), `editing_a_field_makes_custom`, `serde_round_trip`.
- [ ] Implement; register layer and wasm crate; commit.

### Task 3: Picture re-encode (`coursecraft-codecs::picture`)

**Produces:** `fn reencode_picture(bytes: &[u8], settings: &PictureSettings, slide_long_side: u32) -> Option<Encoded>`, `struct Encoded { bytes: Vec<u8>, ext: &'static str }`. `None` = ship the original.

- [ ] Tests: `jpeg_quality_shrinks_large_photo`, `resizes_to_longest_side`, `alpha_picture_never_becomes_jpeg` (→ `webp`), `larger_result_keeps_original`, `undecodable_media_ships_as_is`, `exif_orientation_applied`, `original_codec_with_resize_keeps_format`.
- [ ] Implement on `craft_image_codecs::{decode, encode, upright…}`; resize with a box/triangle filter written here (no `image`). Commit.

### Task 4: Audio re-encode (`coursecraft-codecs::audio`)

**Produces:** `fn reencode_audio(bytes: &[u8], ext_hint: Option<&str>, settings: &AudioSettings) -> Option<Encoded>`; `fn decode_pcm(bytes, ext_hint) -> Result<Pcm, CodecError>` (shared with playback); `fn encode_ogg_opus(buf: &AudioBuffer, bitrate_bps: u32) -> Result<Vec<u8>, …>` (OpusHead + `opus_tags` + `PageWriter`, 48 kHz resample, pre-skip 312).

- [ ] Tests: `aac_m4a_at_bitrate` (decodes back, size ≈ bitrate × duration ±25 %), `mp3_output_decodes`, `opus_ogg_output_decodes`, `mono_when_voice_downmixes_identical_channels`, `keeps_stereo_when_channels_differ`, `resamples_to_32k`, `larger_result_keeps_original`, `undecodable_media_ships_as_is`.
- [ ] Implement (linear-phase windowed-sinc resampler here); commit.

### Task 5: Playback decodes with craft-audio

**Files:** `crates/playback/src/lib.rs` (`seekable_decoder` and its callers), `crates/playback/Cargo.toml`, workspace `rodio` → `default-features = false, features = ["playback"]`.

- [ ] Test `sound_seek_back_restarts_from_pcm` (existing seek tests stay green); replace `rodio::Decoder` by `coursecraft_codecs::decode_pcm` → `SamplesBuffer` (seek is a sink rebuild from offset). Remove `seekable_decoder`. Commit.

### Task 6: Pictures decode/encode through craft-image-codecs

**Files:** `crates/media/src/{lib.rs,animation.rs,metafile.rs,svg.rs}`, `crates/export/src/pages.rs`, `crates/ui-egui/src/alt_text.rs`, `crates/publish/src/lib.rs` (JPEG re-encode now via codecs), Cargo files.

- [ ] Existing media/export/ui tests stay green; animated GIF/WebP frames through `craft_image_codecs` GIF/WebP frame APIs; resize via `coursecraft_codecs::picture::resize_rgba`. Remove `image` from workspace deps when unused (resvg keeps its own). Commit.

### Task 7: Model — `PublishSettings.output`

**Files:** `crates/course/src/model/types.rs`, `crates/course/Cargo.toml` (dep `coursecraft-codecs`), new-course constructor in engine, `docs/spec/course-model.md`.

- [ ] Tests: `old_image_quality_loads_as_custom_jpeg`, `missing_output_is_original`, `new_course_defaults_to_high`, `output_omitted_when_none`.
- [ ] `fn PublishSettings::effective_output(&self) -> OutputQuality`; `image_quality` read-only legacy (folded into `output` on load; never written). Commit.

### Task 8: Video transcode (`coursecraft-video::transcode`, native)

**Produces:** `fn transcode(path: &Path, settings: &VideoSettings, audio: &AudioSettings, progress: &dyn Fn(f32)) -> Result<Option<Encoded>, VideoError>` (MP4 H.264/AV1 + AAC via `Mp4Writer`; WebM VP9 + Opus via matroska mux).

- [ ] Tests: `h264_720p_from_1080p_fixture`, `keeps_original_when_not_smaller`, `vp9_webm_plays_back` (decodes through `VideoFile`), `av1_mp4_plays_back`. Commit.

### Task 9: Publish applies output quality

**Files:** `crates/publish/src/{lib.rs,transcode.rs,tests.rs}`.

**Produces:** `trait MediaTranscoder { fn transcode(&self, src: &str, role: MediaRole, bytes: &Arc<[u8]>, q: &OutputQuality) -> Option<Encoded>; }`; `DefaultTranscoder` (pictures + audio); `PackageInput.transcoder: Option<&dyn MediaTranscoder>`; `fn rewrite_media_srcs(course_json: &str, map: &HashMap<String,String>) -> String` (walks JSON, replaces string values equal to a mapped src under media keys only).

- [ ] Tests: `renamed_sources_never_collide`, `resource_shared_with_picture_keeps_bytes`, `course_json_srcs_match_package_files` (visit_course_media on rewritten course ⊆ package paths), `original_preset_is_byte_identical` (golden package unchanged). Commit.

### Task 10: Desktop/CLI transcoder with video and cache; size estimate

**Files:** `crates/codecs/src/estimate.rs`, `apps/coursecraft/…` publish call, `apps/coursecraft-cli/…`, `crates/engine` (`course.set_publish_settings` accepts `output`), `docs/cli.md`.

- [ ] `fn estimate(items: &[(MediaRole, u64 /*bytes*/, Option<f64> /*secs*/, Option<(u32,u32)>)], q: &OutputQuality) -> (u64, u64)`; tests `estimate_audio_is_bitrate_times_duration`, `estimate_never_exceeds_original`.
- [ ] `CachedTranscoder` in the user cache dir keyed by blake3(bytes) + settings JSON; test `second_publish_hits_cache`. Commit.

### Task 11: Output quality UI

**Files:** `crates/ui-egui/src/course_settings.rs` (+ `editor.ui.course_settings` state), `docs/ui/ribbon.md`, `docs/ui/feature-parity.md` (rows + summary counts), `docs/roadmap.md` (M43 publish quality), `CHANGELOG.md`.

- [ ] Preset combo + estimate line; rows Pictures / Video / Audio with codec combo and knobs; video row disabled on wasm with reason; dispatches `course.set_publish_settings`. UI test `output_quality_preset_dispatches_command`. Commit.

### Task 12: Remove obsolete code

- [ ] Delete `recompress_jpeg`, `is_jpeg_src` path, `MIN_IMAGE_QUALITY` writers, `recompress_images` UI state, "Original files" rows, rodio symphonia features, `image` workspace dep; `cargo machete`-style check that no unused deps remain; `cargo xtask ci` green. Commit.
