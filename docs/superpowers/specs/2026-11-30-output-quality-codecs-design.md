# Output quality: craft-libs codecs and publish presets

Status: approved by the owner on 2026-11-30 (default preset **High**).

## Why

SCORM packages often weigh gigabytes because audio and pictures ship at studio quality. A learner
does not need that, and the extra bytes cost bandwidth on every launch. Authors need one place,
Course settings › General › **Output quality**, to choose presets or exact settings for what
publish writes.

## Goals

- Publish (SCORM 1.2/2004, xAPI, cmi5, Web, LTI) re-encodes pictures, audio and video from the
  course's Output quality settings. Project files stay untouched.
- Presets: **Original**, **High** (default for new courses), **Standard**, **Light**, and
  **Custom** once any single control changes.
- Per kind, a final codec and its quality knobs:
  - Pictures: Original / JPEG / WebP (lossy, keeps transparency) / PNG; quality; longest side.
  - Video: Original / H.264 (MP4) / VP9 (WebM) / AV1 (MP4); quality; max resolution.
  - Audio: Original / AAC (M4A) / MP3 / Opus (Ogg); bitrate; mono for voice; sample rate.
- An estimate of the package size before and after, next to the preset.
- Same settings through `course.set_publish_settings` (CLI, MCP).
- Every codec is a pure-Rust craft-libs crate: `craft-audio` replaces rodio's symphonia decoding,
  `craft-image-codecs` replaces direct `image` crate use, `craft-video` stays for video.

## Non-goals

- Compressing media at import time, or rewriting project media.
- Re-encoding Resources (learner downloads), fonts, captions, Lottie, web objects.
- Video re-encoding in wasm builds (the web editor shows the video row disabled with its reason).

## Anti-goals

- A re-encode that makes a file larger ships: the original is kept instead.
- A picture with transparency loses it: such pictures never become JPEG (WebP or PNG instead).
- A codec browsers cannot play is offered.
- Existing courses change output silently: a course with no Output quality settings stays
  **Original**; only new courses start on **High**.

## Presets

| Preset | Pictures | Video | Audio |
|---|---|---|---|
| Original | as is | as is | as is |
| High | JPEG 90, longest side ≤ 2× slide | H.264 1080p, high | AAC 160 kbit/s stereo |
| Standard | JPEG 80, ≤ 2× slide | H.264 720p, medium | AAC 96 kbit/s, mono when the voice is mono |
| Light | WebP 70, ≤ 1× slide | H.264 540p, low | AAC 64 kbit/s mono, 32 kHz |

"Mono when the voice is mono": the encoder downmixes when the channels are (near-)identical.
"Light" forces mono.

## Approaches considered

- **A. Re-encode at publish (chosen).** Non-destructive, reversible, extends the existing JPEG
  re-encode. Cost: slower publish; mitigated by a disk cache for video on desktop/CLI.
- B. Compress at import. Loses originals, double lossy compression. Rejected.
- C. A separate "Optimize media" command. Easy to forget, so heavy packages keep shipping. Rejected.

## Design

- **Model** (`coursecraft-course`, `PublishSettings`): a new optional `output` block
  (`preset`, `pictures`, `video`, `audio`), serde with `deny_unknown_fields`, omitted when absent.
  The old `image_quality` still loads and maps to Custom with JPEG at that quality.
  New courses get `output = High`. `docs/spec/course-model.md` documents it.
- **Codecs crate** (`coursecraft-codecs`, new, L1 standalone, wasm-safe): picture re-encode
  (decode, upright, resize, encode, alpha rule, keep-if-smaller) on `craft-image-codecs`; audio
  re-encode (decode, downmix, resample, encode) on `craft-audio`; size estimate helpers.
- **Video** (`coursecraft-video`, native only): `transcode` that decodes, scales and encodes with
  `craft-video`, muxing MP4 (H.264, AV1) or WebM (VP9) with the audio re-encoded too.
- **Publish**: the media loop asks a `MediaTranscoder` (trait) for each player image, audio,
  background audio, video and logo/cover. When the result changes the format, the file is
  renamed (new extension; a suffix on clash) and `course.json` in the package is rewritten to the
  new `src`. The default transcoder does pictures and audio; desktop and CLI pass one that also
  does video and caches results under the user cache dir keyed by content hash and settings.
- **Decoders**: playback decodes sounds with `craft-audio` into PCM and plays them through rodio's
  output only (rodio without symphonia); `coursecraft-media`, `publish`, `export` and `ui-egui`
  use `craft-image-codecs` instead of `image`. craft-libs codec crates move to a commit that
  has `craft-image-codecs` and the Opus encoder.
- **UI**: the Output quality section of Course settings becomes the preset combo, the estimate
  and one row per kind, all strings through `tl!`. `docs/ui/ribbon.md` and `feature-parity.md`
  (publish quality for video and audio, now built) update in the same change.

## Left to the builder

Exact quality-to-encoder parameter maps, cache layout, rename suffix, estimate heuristics
(bitrate × duration for audio and video; pixels × a per-codec factor for pictures).
