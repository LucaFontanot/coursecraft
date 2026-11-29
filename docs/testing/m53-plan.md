# M53 plan: Medium and low-severity bugs from the Carbon review

Source: the Gemini 4 Carbon code review of 2026-11-29 (`Output/carbon-review-2026-11-29.md`). Each item below is copied from that report.

> **Reviewer notes (override the plan):**
> - The review is not proven. **Before fixing any item, confirm it in the current code** (line numbers may have moved). If an item is wrong, already fixed or not reproducible, skip it and say so in the step's notes and in the report. Never "fix" working code to match the review.
> - Fix the root cause with the smallest safe change. **No new features and no refactors** beyond what a fix needs (a refactor milestone comes later).
> - Every fix gets a regression test in the same step (a test that would fail without the fix), unless the item is native-OS-only code that cannot run in tests; then say so.
> - Runtime (player) behaviour changes update `docs/spec/triggers.md` in the same step. Editor UI changes follow `docs/ui/`.
> - Keep all CourseCraft rules: never crash, everything is a command, one runtime, layering, wasm stays working, clean-room.
> - Group related items into one step where they touch the same files; aim for 10–16 steps.
> - Items held for the owner's decision are NOT in this plan (B-07 SCORM href encoding, B-39 runtime spec disagreements, B-42 web object sandbox). Do not touch them. B-19 is already fixed.
> - B-36 is Windows/Linux video decode; keep it minimal and covered by a pure-Rust conversion test where possible.

## Items

#### B-21: Video poster paths are never validated, allowing path traversal strings or non-image files into courses
- **Where:** `crates/course/src/validate.rs:3112-3133`
- **What is wrong:** `visit_course_media` bundles `ObjectKind::Video.poster` as a media file when saving and publishing, **but `check_object_kind` ignores `poster` via `..`**:
  ```rust
  ObjectKind::Video {
      src, cues, captions, volume, trim, ..
  } => {
  ```
- **What a user would notice:** A `course.json` with an invalid, empty, `../` traversal, or `.mp4` path in a video's `poster` field passes `validate` with zero errors and only fails or misbehaves later during publishing or saving.
- **Suggested fix:** Destructure `poster` explicitly in `check_object_kind` (`validate.rs:3112`) and validate any `Some(p)` using the same safe-relative-path and raster/SVG extension checks used for `ObjectKind::Image.src`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-22: SVGs with embedded `<image>` data URLs bypass memory limits via nested SVGs or multiple compressed PNGs
- **Where:** `crates/media/src/svg.rs:24-63`
- **What is wrong:** `image_href_resolver` checks `Limits::default().max_decoded_bytes` (64 MiB) *independently per `<image>`* rather than cumulatively across the SVG, and returns `Some(kind)` unchecked for nested `ImageKind::SVG(_)`:
  ```rust
  ImageKind::PNG(bytes) | ... => raster_within_limits(bytes).then_some(kind),
  ImageKind::SVG(_) => Some(kind),
  ```
  A 500 KiB SVG containing 50 tiny solid-color 4096×4096 PNG data URLs passes `MAX_SVG_BYTES` and `MAX_SVG_ELEMENTS` while allocating `50 × 64 MiB = 3.2 GiB` of decoded pixels in `usvg`, and nested SVG data URLs skip both `MAX_SVG_BYTES` and `count_nodes`.
- **What a user would notice:** Importing or previewing a crafted SVG containing repeated inline data-URL images or nested SVGs can spike memory into gigabytes and crash CourseCraft.
- **Suggested fix:** Track cumulative decoded raster bytes across the entire `parse()` call via a shared counter capped at `Limits::default().max_decoded_bytes`, and either refuse nested `ImageKind::SVG` data URLs or recursively enforce `MAX_SVG_BYTES` and cumulative node/pixel budgets.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-23: Changing playback speed (`1.5x`, `2x`, `0.5x`) on desktop breaks video lip-sync and captions
- **Where:** `crates/playback/src/lib.rs:1650-1662, 1719-1741`
- **What is wrong:** Desktop audio applies speed via `sink.set_speed(rate)`, **but `rodio::Sink::get_pos()` measures unscaled wall-clock stream time rather than media-timeline time**; `DesktopBackend` feeds that unscaled `get_pos()` straight to the video worker and caption timer:
  ```rust
  let pos = u64::try_from(track.sink.get_pos().as_millis()).ok();
  if let Ok(mut state) = worker.shared.lock() {
      state.audio_position_ms = pos;
  }
  ```
  At `2.0x`, 5 seconds of playback consumes 10 seconds of audio while `get_pos()` reports `5000 ms`, holding video frames and captions at `1.0x` until the audio track ends halfway through the video.
- **What a user would notice:** Selecting `1.5x` or `2x` speed in desktop preview plays video sound fast while the video picture and captions lag behind at normal `1x` speed.
- **Suggested fix:** Track scaled media position per `Track` (integrating `elapsed * rate` across rate changes, seeks, and pauses instead of reading raw `sink.get_pos()`) and publish that media timestamp to `audio_position_ms` and `position_ms()`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-24: Videos and web objects placed inside a Lightbox slide are hidden in the published web player
- **Where:** `crates/render/src/media_driver.rs:562-570`, `apps/coursecraft-player/src/web_object.rs:48`, `apps/coursecraft-player/src/app.rs:1318`
- **What is wrong:** Both `MediaDriver::sync_video_rects` and `WebObjects::sync` hide *all* DOM `<video>` and `<iframe>` elements whenever `player.lightbox_open()` is true—even though `player.current_slide()` during an open lightbox *is* the lightbox slide itself:
  ```rust
  if hide_overlays || player.lightbox_open() {
      for vid in self.laid_out.drain() {
          self.backend.layout_video(&vid, None);
      }
      return;
  }
  ```
- **What a user would notice:** Opening a Lightbox slide that contains a video or embedded web object shows a blank area with audio playing in the background in the published HTML5 player, even though the video showed up in desktop preview.
- **Suggested fix:** Remove `|| player.lightbox_open()` from `MediaDriver::sync_video_rects` and `WebObjects::sync` (`current_slide()` already scopes active IDs to the lightbox slide, so base-slide DOM overlays are automatically hidden while the lightbox's own video/iframe renders inside the lightbox viewport).
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-25: Screen-reader actions and player drawer animations stall when a slide is paused or its timeline has ended
- **Where:** `apps/coursecraft-player/src/a11y.rs:329-520`, `apps/coursecraft-player/src/app.rs:1265-1292`, `crates/render/src/player_frame.rs:1166-1176`
- **What is wrong:** Three repaint-scheduling gaps stall the player when no timeline clock is actively ticking:
  1. DOM `click`/`input`/`change`/`keydown` closures in `a11y.rs` push events to `pending` without calling `egui::Context::request_repaint()`.
  2. `app.rs:1265-1292` drains `frame_output.inputs` *after* `PlayerFrame::show` has already painted the frame without requesting a follow-up repaint when the new state is paused/ended.
  3. `PlayerFrame::show` (`player_frame.rs:1166-1176`) checks `running` for timelines and transitions, **but forgets `self.drawer_anim_start.is_some()`** (and blocks drawer clicks while `progress < 1.0` at line 3091):
     ```rust
     if running {
         ui.ctx().request_repaint();
     }
     ```
- **What a user would notice:** After a slide's timeline finishes, clicking the Menu/Glossary button can leave the sidebar stuck half-open and unclickable until the mouse moves, and screen-reader button activations don't update the screen until another event wakes the canvas.
- **Suggested fix:** Pass an `egui::Context` clone into `a11y.rs` event closures and call `ctx.request_repaint()`, call `ctx.request_repaint()` in `app.rs` whenever `frame_output.inputs` or `a11y_inputs` is non-empty, and include `self.drawer_anim_start.is_some()` in `PlayerFrame`'s repaint condition.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-26: By-paragraph and by-letter animations break hyperlinks, stack duplicate bullets, and show ghost shadows at `t = 0`
- **Where:** `crates/render/src/sequence.rs:94-155`, `crates/render/src/view.rs:59-77`, `crates/render/src/text_layout.rs:1608`, `crates/render/src/paint.rs:2147`
- **What is wrong:** `expand_sequenced_items` clones an `ObjectItem` into N items sharing the exact same `item.id` with transparent hidden runs. Because `SlideView::link_rects` (`view.rs:64`) calls `self.link_rects.insert(item.id.clone(), rects)` on each clone, **the last paragraph/letter overwrites `link_rects` for the whole object**—and stays expanded even *after* the entrance finishes (`sequence.rs:111`). In addition, `by_letter` redraws every list bullet up to 200 times on top of itself (`text_layout.rs:1608`), and `paint_shape_effects` (`paint.rs:2147`) draws full drop shadows and glows on `opacity == 0.0` clones before their turn starts.
- **What a user would notice:** On any text box using a "By paragraph" or "By letter" entrance animation, hyperlinks in earlier paragraphs never respond to clicks, list bullets turn extra dark/jagged, and drop shadows appear before the text fades in.
- **Suggested fix:** Skip sequenced expansion once the entrance has completed and no exit is active, merge (rather than overwrite) non-transparent link rects across sequenced parts in `SlideView`, draw list markers only on the first letter slice of each paragraph, and skip `paint_Item` / `paint_shape_effects` when `item.opacity <= 0.0`.
- **Severity:** Medium | **Effort:** Medium | **Confidence:** Sure

#### B-27: Fading a group makes custom and system fonts flash back to Inter until the fade finishes
- **Where:** `crates/render/src/offscreen.rs:844-848`
- **What is wrong:** When rendering a semi-transparent group (`0.0 < opacity < 1.0`), `render_group_to_rgba` spins up a fresh `egui::Context` and calls raw `ctx.set_fonts((**defs).clone())` instead of `crate::fonts::set_fonts_and_track(ctx, (**defs).clone())`:
  ```rust
  if let Some(defs) = &font_defs {
      ctx.set_fonts((**defs).clone());
  }
  ```
  `resolve_font_family` checks `installed_families(ctx)`, which reads `cc_installed_font_families` from `ctx.data`—populated only by `set_fonts_and_track`. Because that key is missing on the group's temporary context, every custom/imported/system font falls back to Inter during the fade and snaps back once opacity hits `1.0`.
- **What a user would notice:** Grouped headings or cards using custom brand fonts visibly switch to the default Inter font while fading in or out, then jump back to the brand font at the end of the fade.
- **Suggested fix:** Replace `ctx.set_fonts((**defs).clone())` at `offscreen.rs:845` with `crate::fonts::set_fonts_and_track(ctx, (**defs).clone())`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-28: Editing a state's "Text" field in the States panel does nothing when the state already has rich-text runs
- **Where:** `crates/ui-egui/src/states.rs:93-99, 1827-1839`
- **What is wrong:** `object.patch_state` updates `state.text` without clearing `state.runs`, and at render/play time `state.runs` takes priority over `state.text` (`docs/spec/triggers.md:100`):
  ```rust
  let patch = if new_text.is_empty() {
      serde_json::json!({ "text": serde_json::Value::Null })
  } else {
      serde_json::json!({ "text": new_text })
  };
  ```
- **What a user would notice:** Typing new text into a state's "Text" override box in the States panel appears to do nothing on the slide whenever that state previously had styled text runs.
- **Suggested fix:** Include `"runs": null` (or rebuild `runs` preserving the first run's style) when `states.rs` patches `"text"`, and initialize `buf.text_override` from `runs_plain_text(runs)` when `state.runs` is present.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-29: Dropping a `.pptx` file onto the editor discards unsaved work without asking, and `.ccraft-folder` drops fail
- **Where:** `apps/coursecraft/src/main.rs:1751-1789, 3371-3412`
- **What is wrong:** On desktop (`1760-1772`) and web (`3371-3401`), dragging and dropping a `.pptx` file calls `load_pptx_bytes` immediately without `confirm_discard_then(...)`, wiping an unsaved course with no prompt. Furthermore, dropping a `.ccraft-folder` directory on desktop skips `path.is_dir()` (`line 1756`) unless it lacks an extension, and dropping a `.ccraft` file on web passes zip bytes into `Course::from_json` (`line 3390`), failing with an invalid UTF-8/JSON error.
- **What a user would notice:** Dragging a PowerPoint deck onto the CourseCraft window immediately overwrites an unsaved course without a "Save changes?" prompt, while dragging a `.ccraft-folder` on desktop or `.ccraft` in the browser fails to open.
- **Suggested fix:** Route desktop `.pptx` drops through `confirm_discard_then(PendingAction::ImportPptxPath(path))`, check `coursecraft_format::is_project_folder(&path)` before checking extensions on desktop drops, and handle `.ccraft` zip archives via `coursecraft_format::load_project` in the web drop handler.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-30: Background AI jobs from a previous project can overwrite text and media in a newly opened project
- **Where:** `crates/ui-egui/src/lib.rs:2329-2340`, `crates/ui-egui/src/translate_ai.rs:435-443`
- **What is wrong:** `Editor::replace_course` resets `alt_text.generating = false`, `captions_ai.pending = None`, and `speech_ai.pending = None`, **but the desktop host (`apps/coursecraft/src/main.rs`) still holds the in-flight HTTP threads and delivers their `AiReply` to `receive_ai_reply(purpose, ...)`**. Worse, `translate_ai` isn't cleared at all in `replace_course`, and if the newly opened course is at `revision == 0` (matching the blank/fresh `start_revision == 0`), `apply_ai_translation` applies Course A's translated strings onto Course B!
- **What a user would notice:** Starting an AI translation, voiceover, or caption job and then opening another course before it finishes can inject audio files or overwrite text inside the newly opened course.
- **Suggested fix:** Give each `Editor::replace_course` call a monotonically increasing `course_epoch: u64` (tagged onto every outgoing `EditorRequest::AiChat` / `AiBinary` / `AiTranscribe` request) so replies from an older `course_epoch` are ignored, and reset `self.ui.translate_ai = Default::default()` inside `replace_course`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-31: AI translation and XLIFF import reject ordinary sentences containing two percent signs (like `"60% to 85%"`)
- **Where:** `crates/ai/src/translate_prompt.rs:323-355`, `crates/format/src/xliff.rs:2035-2064`
- **What is wrong:** Both `percent_multiset` (AI translation) and `percent_placeholders` (XLIFF import) scan for any pair of `%` characters without checking `coursecraft_course::valid_var_ref_token`:
  ```rust
  if let Some(end_rel) = after_open.find('%') {
      let inner = &after_open[..end_rel];
      if !inner.is_empty() { out.push(format!("%{inner}%")); }
  ```
  In `"Score 60% to 85% to pass"`, the substring `" to 85"` between the two `%` signs is treated as a variable `% to 85%`! Because the translated sentence (`"Obtenez 60 % à 85 %..."`) naturally changes `" to "`, AI translation discards the batch and XLIFF import fails with `PlaceholderMismatch`.
- **What a user would notice:** Slides mentioning two percentages (such as `"Passing range: 70% to 100%"`) fail XLIFF translation import with a variable-placeholder error and are skipped by AI translation.
- **Suggested fix:** Check `coursecraft_course::valid_var_ref_token(inner)` inside both `percent_multiset` and `percent_placeholders` (matching `crates/logic/src/text.rs`)—if `inner` is not a valid variable token, advance past only the single `%` so real `%var%` references later on the line are still checked.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-32: XLIFF import corrupts translations when CAT tools include `<alt-trans>` translation-memory suggestions
- **Where:** `crates/format/src/xliff.rs:1032-1075`
- **What is wrong:** Standard XLIFF 1.2 allows `<alt-trans><source>...</source><target>...</target></alt-trans>` inside `<trans-unit>` for fuzzy translation-memory matches (emitted by Trados, MemoQ, Phrase, and Crowdin). `parse_xliff` switches `section = Section::Target` on *every* `<target>` tag regardless of whether the parser is inside `<alt-trans>`:
  ```rust
  "target" => {
      section = Section::Target;
      if let Some(unit) = &mut unit {
          unit.target.get_or_insert_with(ParsedText::default);
      }
  }
  ```
- **What a user would notice:** Importing a translated `.xlf` file saved from Trados, MemoQ, or Crowdin glues fuzzy translation-memory suggestions onto the end of every translated sentence on the slides.
- **Suggested fix:** Track `alt_trans_depth: usize` on `<alt-trans>` start/end events in `parse_xliff` and ignore `<source>`, `<target>`, and `<g>` elements whenever `alt_trans_depth > 0`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-33: MP4 export stops after Slide 1 on locked-navigation courses and restarts paused audio from `0:00`
- **Where:** `crates/export/src/mp4.rs:400-403, 491-498`
- **What is wrong:** Two defects break `export_mp4`:
  1. `slide_finished` advances slides by sending `Input::Next` (`line 492`), which `Player` ignores whenever `player.show_nav` is `false` or `navigation` is `Locked`/`Restricted` with an unsubmitted gate—making `self.player.state().slide == before` true and terminating the video after Slide 1!
  2. `MediaOp::Pause` calls `self.mixer.end(object)` (`line 401`) while `self.video.pause(object, t)` pauses video in place; resuming later restarts the audio track from `0:00` while the video frames continue from the paused timestamp:
     ```rust
     MediaOp::Pause => {
         self.mixer.end(object);
         self.video.pause(object, t);
     }
     ```
- **What a user would notice:** Exporting a compliance course with locked/restricted navigation to `.mp4` produces a video of only the first slide, and any slide trigger that pauses and resumes a video knocks its audio back to the beginning.
- **Suggested fix:** Add pause/resume offset tracking to `AudioMixer` matching `VideoStates::pause`, and in `slide_finished` fall back to advancing to the next linear slide in play order when `Input::Next` is blocked purely by navigation chrome (`show_nav: false` or `Restricted`).
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-34: PDF and Word exports leave rich-text slides blank and drop `\n` line breaks in Word
- **Where:** `crates/export/src/pages.rs:215-254`, `crates/export/src/docx.rs:254-281`, `crates/export/src/pdf.rs:227-233`
- **What is wrong:** `collect_slide_text` (`pages.rs:215-254`) reads `ObjectKind::Text.text` and `ShapeText.text`, **completely ignoring `runs` when `text` is empty** (which `coursecraft-course` permits on rich-text objects) and omitting `ObjectKind::Marker` cards altogether. Also, `docx.rs:254-281` writes multi-line strings inside `<w:t>` without converting `\n` into `<w:br/>` (Word collapses raw newlines to spaces), and `pdf.rs:227` encodes `/Title` metadata with WinAnsi instead of UTF-16BE BOM (`FEFF`), garbling non-Latin titles in PDF viewers.
- **What a user would notice:** Handouts exported to PDF or Word are missing rich-text body copy and marker callouts, and multi-line paragraphs run together on a single line in Word.
- **Suggested fix:** Extract text from `runs` whenever `runs` is non-empty in `collect_slide_text` (and include `Marker` titles/bodies), split `\n` into `<w:br/>` elements in `docx.rs`, and write PDF `/Title` strings as UTF-16BE hex (`<FEFF...>`).
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-35: PowerPoint import clips slide backgrounds to `1280×720`, ignores shape Quick Styles, and duplicates master images on every slide
- **Where:** `crates/pptx/src/lib.rs:2503-2520, 3945-3948, 4849-4884`, `crates/pptx/src/theme.rs:58-66`, `crates/pptx/src/timing.rs:732-739`
- **What is wrong:** Four fidelity bugs affect `.pptx` import:
  1. `make_background_shape` (`lib.rs:2513-2514`) hardcodes `w: 1280.0, h: 720.0` instead of `layout.slide_w` and `layout.slide_h`, leaving white/default bars on 4:3, 16:10, or portrait decks:
     ```rust
     frame: Rect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0, rotation: 0.0 },
     ```
  2. `import_picture` (`lib.rs:3945-3948`) neither deduplicates archive paths nor caches validation, re-decoding and saving a slide master's logo 50 separate times (`image1.png`, `image1-2.png`, …, `image1-50.png`).
  3. Shapes styled via PowerPoint `<p:style><a:fillRef>` Quick Styles (the default when inserting a shape in PowerPoint!) have no explicit `<a:solidFill>` in `<p:spPr>` and import as flat `#D9D9D9` grey (`lib.rs:4849-4884`).
  4. `ThemePalette::slot_rgb` (`theme.rs:58-66`) checks `slots` before `clr_map`, ignoring `<p:clrMap>` dark/light background remapping (`bg1="dk1", tx1="lt1"`), and `convert_motion_path` (`timing.rs:732-739`) shifts unanchored paths by `(+w/2, +h/2)`.
- **What a user would notice:** Importing a real-world PowerPoint deck cuts off backgrounds on non-16:9 slides, turns themed blue/accent shapes flat grey, inverts text/background contrast on dark-master slides, and bloats `.ccraft` size with duplicate master images.
- **Suggested fix:** Use `(layout.slide_w, layout.slide_h)` in `make_background_shape`; map archive media paths once in a `HashMap<String, String>` so shared master/layout images are decoded and stored once; resolve `<p:style>` `<a:fillRef>`/`<a:lnRef>`/`<a:fontRef>` against the theme palette; check `clr_map` before `slots` in `slot_rgb`; and start unanchored relative motion paths at `(0, 0)` relative to top-left.
- **Severity:** Medium | **Effort:** Medium | **Confidence:** Sure

#### B-36: Windows and Linux video decode garbles colours on standard I420 (3-plane) MP4 files
- **Where:** `crates/video-native/src/lib.rs:992-1045, 1344-1375, 1618-1645`
- **What is wrong:** Both Media Foundation (`MFVideoFormat_IYUV` / `I420`, `line 1353`) and GStreamer (`VideoFormat::I420`, `line 1621`) accept 3-plane 4:2:0 YUV (`Y` plane followed by separate `U` and `V` planes) and pass the buffer into `nv12_to_rgba`, which expects **2-plane interleaved UV** (`NV12`):
  ```rust
  // `nv12_to_rgba` reads interleaved [U0, V0, U1, V1, ...] from `uv_plane`
  ```
- **What a user would notice:** Playing or exporting MP4 videos encoded in planar I420/IYUV on Windows or Linux renders smeared purple/green colour artifacts across the picture.
- **Suggested fix:** Either restrict the requested output subtype/caps on Windows and Linux to `NV12` / `BGRA` / `RGBA` (all handled natively by Media Foundation's color converter and GStreamer `videoconvert`), or add a 25-line `i420_to_rgba` converter for 3-plane buffers.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-37: cmi5 / xAPI tab-close flush drops the `terminated` statement when queued statements exceed browsers' 64 KiB `keepalive` cap
- **Where:** `crates/lms/src/lrs.rs:941-1018`
- **What is wrong:** Browser `fetch(..., { keepalive: true })` enforces a **64 KiB cumulative limit shared across all concurrent in-flight keepalive requests** in the document, yet `send_keepalive_batches` splits statements into multiple `60,000`-byte `keepalive: true` POSTs and then sends another `keepalive: true` state PUT (`send_keepalive_progress`):
  ```rust
  if !batch.is_empty() && size + item_size + separator > MAX_KEEPALIVE_BODY {
      batches.push(std::mem::take(&mut batch)); ...
  ```
  The second batch exceeds the browser's global 64 KiB keepalive quota and throws synchronously—dropping the last batch, which contains the cmi5-mandatory `terminated` statement!
- **What a user would notice:** Closing a cmi5 course tab while several quiz interaction statements are still queued causes the browser to reject the final `terminated` statement, leaving the cmi5 session marked abandoned in the LMS.
- **Suggested fix:** Reserve ~16 KiB for the mandatory cmi5 lifecycle statements (`completed`/`passed`/`failed` + `terminated`) and progress state `PUT`—sending those *first* under a single shared `< 60 KiB` total keepalive budget across `finish_session`—before attempting best-effort flushing of older non-critical statements.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-38: SCORM text truncation counts Unicode characters instead of UTF-16 units, and sanitized interaction IDs can collide
- **Where:** `crates/lms/src/bridge.rs:408-413`, `crates/lms/src/interaction.rs:102-114, 136-140`
- **What is wrong:** Two edge cases can trigger SCORM LMS rejections:
  1. `truncate_chars` (`bridge.rs:408-413`) caps `cmi.interactions.n.description` (250 SPM) and learner responses by `.chars().take(max)`, but JavaScript/LMS strings measure UTF-16 code units (`encode_utf16().count()`), where each emoji is 2 UTF-16 units.
  2. `sanitize_id_len` (`interaction.rs:102-114`) maps every non-ASCII/punctuation character to `'_'`; two distinct slide/question IDs that map to the same `'_'` pattern produce identical `cmi.interactions.n.id` strings, triggering SCORM 2004 Error `406` (`Data Model Element Type Mismatch` / duplicate ID).
- **What a user would notice:** Quizzes containing emojis in question prompts or non-ASCII slide IDs can have interaction records rejected by strict SCORM 1.2 and SCORM 2004 LMSs.
- **Suggested fix:** Truncate SCORM strings by UTF-16 code-unit count (`c.len_utf16()`) without splitting surrogate pairs, and when `sanitize_id_len` modifies an ID (or collides with an existing interaction ID in `InteractionTracker`), append a short deterministic hash suffix within the 255/4000-char budget.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-40: Moving a slide into a question bank, pasting slides with Path links, Find & Replace, and Slide Size scaling miss edge cases in `coursecraft-engine`
- **Where:** `crates/engine/src/commands/slide.rs:865-901, 1966-2015`, `crates/engine/src/commands/course.rs:647-671`, `crates/engine/src/slide_size.rs:342-350`
- **What is wrong:** Four editing commands leave model invariants or layout slightly inconsistent:
  1. `bank.move_slide` (`slide.rs:865-901`) removes a slide from `scenes` without checking `slides().count() <= 1` or calling `clean_after_slides_removed`, failing validation if any jump, link, or `start_slide` pointed to it.
  2. `sanitize_copied_object_links` (`slide.rs:1966-2015`) handles `Text`, `Marker`, `Shape`, and `Table` links **but forgets `ObjectKind::Path` and `StateExtraKind::Path`**, causing cross-course `slide.paste` to fail validation when a path label carries a slide link.
  3. `course.replace` (`course.rs:647-671`) mutates text in place without calling `align_paragraphs` (when `\n` count changes) or refitting `point_text` / `Autofit::Grow` frames.
  4. `scale_slide` (`slide_size.rs:342-350`) scales `o.frame` and `question.regions`, **but forgets `question.frame`**.
- **What a user would notice:** Moving a linked slide into a Question Bank or pasting a slide with a linked vector shape fails with an internal validation error, Find & Replace clips auto-sized headings, and changing Slide Size leaves custom quiz choice boxes at the wrong position.
- **Suggested fix:** Call `clean_after_slides_removed` (and guard the last scene slide) in `bank.move_slide`, add `ObjectKind::Path` and `StateExtraKind::Path` to `sanitize_copied_object_links`, run paragraph alignment and `point_text`/`Grow` refit after `course.replace`, and scale `question.frame` in `scale_slide`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-41: Course Map and Logic Guard falsely flag Results slides as unreachable when questions come from a Question Bank
- **Where:** `crates/course/src/course_map.rs:127-209, 258-268, 351-378`, `crates/course/src/logic_guard.rs:122-143, 411-427`
- **What is wrong:** When a `slide.draw` placeholder has `show_nav: Some(false)` and the drawn slides inside `course.banks` jump to the Results slide from their feedback layers, neither `course_map` nor `logic_guard` inspects `bank.slides` for outgoing jumps or links. Conversely, `unreachable_from_edges` (`course_map.rs:258`) always marks `play_ids.first()` reachable even when `course.start_slide` starts on a different slide!
  ```rust
  if let Some(&first) = play_ids.first() {
      reachable.insert(first);
      queue.push_back(first);
  }
  ```
- **What a user would notice:** Authors building a randomized Question Bank quiz see false "Slide 'Results' cannot be reached" warnings in Course Map and Pre-publish checks even when every bank question jumps to Results.
- **Suggested fix:** Propagate outgoing jump/link edges from the referenced `bank.slides` onto any `slide.draw` placeholder in both `course_map` and `logic_guard`, seed `play_ids.first()` only when `course.start_slide.is_none()`, and include `Marker`/`Path`/`StateDef`/`StateExtra` slide links in both walkers.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-43: Control server and MCP have local security/reliability gaps: world-readable temp token window, 8-socket idle lockout, unbounded line reads, and mistyped `file_save` overwriting the open file
- **Where:** `crates/control/src/server.rs:16-19, 171-193, 340-366`, `crates/control/src/client.rs:74-77, 117-118`, `apps/coursecraft-mcp/src/lib.rs:61-67`, `apps/coursecraft-mcp/src/tools.rs:324-335`
- **What is wrong:** Four control/MCP boundary defects exist:
  1. `write_discovery_file` (`server.rs:340-347`) writes the 32-byte auth token with `std::fs::write` (default `0o644` permissions) *before* `chmod 0600` and ignores `let _ = set_permissions(...)`.
  2. Unauthenticated TCP connections get `READ_TIMEOUT = 600s` (`server.rs:17-19`); 8 idle localhost sockets lock out all MCP/CLI calls for 10 minutes.
  3. `ControlClient` (`client.rs:76, 118`) truncates `port as u16` and calls unbounded `read_line`, and `coursecraft-mcp` (`lib.rs:62`) calls unbounded `reader.lines()`.
  4. In `tools.rs:324-335`, `file_save` drops non-string `"path"` arguments via `and_then(Json::as_str)`, turning `{"path": 123}` into `file.save {}` and **silently overwriting the open course in place**.
- **What a user would notice:** Local processes on a shared machine can briefly read the automation token or stall AI agent connections for 10 minutes, and a malformed MCP `file_save` call overwrites the original project file instead of returning an error.
- **Suggested fix:** Create `control.json.tmp-{pid}` with Unix `OpenOptionsExt::mode(0o600)` + `create_new(true)` inside a `0o700` config dir; use a 5-second pre-auth read timeout before raising it to 600s after token verification; use `u16::try_from` and a capped line reader in `client.rs` and `coursecraft-mcp`; and forward raw non-null arguments from `tools.rs` so `dispatch.rs` rejects mistyped parameters with `-32602`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-44: Headless MCP/control host loses deleted media on Undo after Save As and reads unrelated sibling `media/` folders next to `.ccraft` files
- **Where:** `crates/control/src/host.rs:199, 216-238, 308-338, 581-590, 621-629`
- **What is wrong:** Opening `dir_a/course.json` in `HeadlessHost` leaves `in_memory` empty (`line 623`), relying on lazy disk reads from `self.course_path`. If an agent deletes an image, saves to `dir_b/course.json` (`self.course_path` switches to `dir_b` without copying the deleted image), and then runs `undo`, the restored image's bytes are gone forever. Also, `media_dir_of` (`line 228`) resolves `<parent>/media` even when `course_path` is a `.ccraft` archive, pulling decoy files from `./media/`.
- **What a user would notice:** Undoing an image deletion after "Save As" in a headless MCP session leaves a broken missing-image placeholder, and opening a `.ccraft` file sitting next to a `media/` folder can bundle the wrong files.
- **Suggested fix:** Eagerly load referenced sibling media into `in_memory` when `HeadlessHost::open` opens a `.json` file (matching desktop `files.rs`), return `None` from `media_dir_of` when `course_path` ends in `.ccraft`, and use atomic temp-file writes for `.json` saves.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-45: CLI `diff` misses removed media on media-free folders, `manifest` omits media files, and `render` follows symlinks outside `media/`
- **Where:** `apps/coursecraft-cli/src/lib.rs:404-416, 515-577, 618-623, 2267-2281`
- **What is wrong:**
  1. In `diff` (`lib.rs:559-562`), a project folder without a `media/` subdirectory returns `None` instead of `Some(empty_hashes)`, causing `media_a.as_ref().zip(media_b.as_ref())` to skip media diffing altogether and report `"No differences."` when the last media file was deleted!
  2. `manifest` (`lib.rs:2267-2281`) hardcodes `files: vec!["course.json"]` (omitting `index.html` and all `media/*`) and ignores `slides_viewed`-only tracking for `<adlcp:masteryscore>`.
  3. `DiskCliMedia` (`lib.rs:404-416`) reads `self.0.join(src)` without symlink containment or `max_entry_bytes` checks.
- **What a user would notice:** `coursecraft-cli diff` reports "No differences" after deleting the only image from a folder project, `coursecraft-cli manifest` prints an incomplete SCORM manifest that differs from `publish`, and `render` follows symlinks outside `media/`.
- **Suggested fix:** Return `Some(MediaHashes::new())` for project folders without a `media/` dir (and skip `.DS_Store` / `.ccraft-tmp` in `hash_media_dir`), share the manifest `ManifestSpec` builder between `publish` and `manifest`, and delegate `DiskCliMedia::get` to `read_media_file`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-46: Exporting MP4/PDF/Word breaks Publish's "Open in browser" button, and Windows "Reveal in Explorer" always reports an error
- **Where:** `apps/coursecraft/src/main.rs:2251, 2296, 2412-2431`
- **What is wrong:** First, finishing an MP4, PDF, or Word export overwrites `self.published_path = Some(path)` (`lines 2251, 2296`); clicking **Open in browser** in the Publish dialog afterward tries to unzip `.docx` as a web course (serving an HTTP 404 on `word/document.xml`) or fails on `.mp4`/`.pdf`. Second, `reveal_in_folder` on Windows (`lines 2412-2431`) runs `explorer /select,<path>` and checks `status.success()`, **but Windows `explorer.exe` normally exits with code `1` even when it opens the folder window**, showing a false error toast every time!
  ```rust
  std::process::Command::new("explorer")
      .arg(format!("/select,{}", target.display()))
      .status()
  ```
- **What a user would notice:** Exporting a Word handout makes Publish's "Open in browser" open a broken 404 page, and clicking "Show in folder" on Windows pops up a failure message right after Explorer opens the folder.
- **Suggested fix:** Keep `exported_path: Option<PathBuf>` separate from `published_path` so exports never clobber the last published web package, and on Windows spawn `explorer.exe` via `.raw_arg` (properly quoting paths with spaces) without treating exit code `1` as a launch error.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### B-47: LTI server drops large login POST bodies at 64 KiB, breaks third-party iframe cookies without `Partitioned`, and evicts random active sessions
- **Where:** `apps/coursecraft-lti/src/http.rs:79-85, 251`, `apps/coursecraft-lti/src/server.rs:190-211, 339-345`
- **What is wrong:** `read_request` (`http.rs:79-85`) stops reading headers+body once `buffer.len() >= 65536` even though `MAX_BODY_BYTES` is `256 KiB`—truncating enterprise `id_token` form POSTs carrying large role/group claims at 64 KiB. Also, the launch cookie `coursecraft_lti` omits `Partitioned` (blocked in cross-site LMS iframes under third-party cookie phaseouts) and hardcodes `Path=/` (colliding across courses on the same host), while `insert_bounded` (`server.rs:342`) evicts `map.keys().next()` (an arbitrary `HashMap` bucket, potentially kicking out a student who launched 1 second ago instead of the oldest session).
- **What a user would notice:** Learners launching an LTI course inside an iframe in Safari, Brave, or strict Chrome settings—or from enterprise LMSs with large JWT tokens—fail to launch with a missing-session or invalid-form error.
- **Suggested fix:** Bound only header bytes to `MAX_HEADER_BYTES` while allowing the body loop to read up to `MAX_BODY_BYTES`, add `Partitioned` (CHIPS) to the `SameSite=None; Secure` cookie, and evict expired entries first and oldest `created_at` second (using `VecDeque` or min-scan) in `insert_bounded`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

---

#### B-48: Keyboard focus ring wraps a state's extra badge instead of the main object
- **Where:** `crates/render/src/focus.rs:2400-2420`
- **What is wrong:** `draw_focus_ring` picks the matching `ObjectItem` with `items.iter().find(|item| item.id == object_id)` without checking `!item.is_state_extra`:
  ```rust
  if let Some(item) = items.iter().find(|item| item.id == object_id) {
  ```
  When a custom state has a `behind: true` extra badge (`StateExtra` shares the parent `item.id`), `compose` places that badge *before* the main object in `items`, so the keyboard focus outline wraps the small badge instead of the button (`docs/spec/triggers.md:773`).
- **What a user would notice:** Pressing `Tab` onto a button whose active state has a background badge draws the keyboard focus ring around the badge decoration instead of the button.
- **Suggested fix:** Add `&& !item.is_state_extra` to the `items.iter().find(...)` predicate in `draw_focus_ring`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-49: Saving into a read-only folder freezes for 1.6 seconds and blames a "sync service" instead of permissions, and clicking "Later" on a downloaded update still installs it on quit
- **Where:** `apps/coursecraft/src/files.rs:283-312, 351-371`, `apps/coursecraft/src/updates.rs:745-753`
- **What is wrong:** In `files.rs:351-371`, `is_transient_save_error` classifies *every* `ErrorKind::PermissionDenied` on every OS as a transient sync-service lock, sleeping `50+100+200+400+800 = 1550 ms` on the UI thread and replacing the OS error with `"Another app, such as a sync service, is using this file"` (`line 301`), while `File::create(&tmp)` (`line 283`) also follows pre-existing symlinks. Separately, in `updates.rs:745-753`, clicking **Later** clears `self.pending` without clearing `self.restart`, so if the background download already finished, quitting CourseCraft installs the update anyway!
- **What a user would notice:** Saving into a read-only folder freezes the window and falsely blames Dropbox/OneDrive instead of saying the folder is read-only, and clicking "Later" on an update dialog still installs the update when quitting.
- **Suggested fix:** Treat `PermissionDenied` on `File::create(&tmp)` (when the directory itself is non-writable on Unix) immediately as a read-only/permission message rather than retrying as a sync lock, open `tmp` with `create_new(true)`, and set `self.restart = None` when the user clicks **Later** in `updates.rs`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-50: Named text styles drop custom bullet colours, bullet sizes, and numbering schemes when applied
- **Where:** `crates/course/src/named_styles.rs:60-77, 127-135`
- **What is wrong:** `apply_named_style` and `style_link` copy and compare `paragraph.list` and `paragraph.level`, **but ignore `bullet`, `bullet_color`, `bullet_size`, `number_scheme`, and `start_at`**:
  ```rust
  if wanted.list != ListKind::None {
      paragraph.list = wanted.list;
  }
  ```
- **What a user would notice:** Saving a custom-coloured bullet list or Roman-numeral list as a Named Text Style and applying it to another text box loses the custom bullet character, colour, size, and numbering format.
- **Suggested fix:** Copy and compare `bullet`, `bullet_color`, `bullet_size`, `number_scheme`, and `start_at` alongside `list` and `level` in both `apply_named_style` and `style_link`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-51: Course diff ignores SCORM 1.2 status settings, emphasis animations, and video posters; XLIFF/Find skips resource titles
- **Where:** `crates/course/src/diff.rs:119-200, 899-918, 1122-1141`, `crates/course/src/strings.rs:178-261, 595-628`
- **What is wrong:** `Differ::settings` never compares `course.editor` (which stores SCORM 1.2 `lms_status`), and `Differ::object_kind` omits `Video.poster` while `Differ::object` lacks prose diffing for `emphasis`. In `strings.rs`, `walk_course` (`178-261`) exports glossary terms/definitions **but omits `course.resources[i].title`**, and `string_mut` (`595-628`) uses an early `?` on `rsplit_once("/extra/")` that fails if a custom state name itself contains `"/extra/"`.
- **What a user would notice:** Changing SCORM 1.2 Passed/Completed status or a video poster shows "No differences" in `coursecraft-cli diff`, and learner-visible Resource titles are missing from XLIFF translation exports and Find & Replace.
- **Suggested fix:** Diff `editor.lms_status`, `Video.poster`, and `Object.emphasis` in `diff.rs`; include `course.resources[i].title` in `walk_course` and `string_mut`; and let non-matching `rsplit_once("/extra/")` state names fall through in `string_mut`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-52: WebVTT captions render empty black bars on cue gaps, cut off `<v Speaker Name>` tags, and miss numeric HTML entities
- **Where:** `crates/media/src/webvtt.rs:197-294`
- **What is wrong:** `strip_tags` (`webvtt.rs:249-294`) treats `<var>` as a `<v>` voice tag (`tag_name.starts_with('v')`), drops speaker names containing a period (`<v Dr. Smith>` splits on `.`), decodes only 5 named HTML entities (leaving `&#39;`, `&#x27;`, `&quot;`, and `&mdash;` literal on screen), and `parse_webvtt` keeps cues whose stripped text is empty, causing `paint_caption_bar` to draw an empty dark pill over the video.
- **What a user would notice:** Videos with standard `.vtt` caption files show raw `&#39;` codes for apostrophes, garble speaker names like `<v Dr. Smith>`, and flash empty dark caption boxes when a cue contains only markup.
- **Suggested fix:** Parse the WebVTT tag name up to ASCII whitespace or `.` so `<v Dr. Smith>` strips cleanly and `<var>` isn't confused with `<v>`, decode decimal/hex numeric character references (`&#...;`, `&#x...;`) plus `&quot;`/`&apos;`, and skip cues whose stripped text is empty.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-53: Audio recorder can record silent headphone output instead of a microphone, and desktop video playback writes `/tmp` files non-atomically
- **Where:** `crates/playback/src/record.rs:226, 314`, `crates/playback/src/lib.rs:706-722, 1824-1826`
- **What is wrong:** When `default_input_device()` is `None`, `Recorder` falls back to `devices()`—which yields **both output and input devices** in `cpal`—matching `"Built-in Output"` before `"Built-in Microphone"` and recording silence! Meanwhile `write_temp_video` (`playback/src/lib.rs:706-722`) truncates deterministic `/tmp/coursecraft-video-{hash}.mp4` without temp+rename if `!ok` (racing when two videos share bytes), and `WebBackend::play` (`line 1824`) leaks a `Closure` via `.forget()` on every play call.
- **What a user would notice:** Recording slide narration on systems without a default mic flagged can record total silence from a speaker output device, and two identical videos starting together on desktop can briefly fail to decode.
- **Suggested fix:** Use `host.input_devices()` instead of `host.devices()` in `record.rs`, write temp videos to a PID/counter-unique temp file inside a `0o700` directory before atomic `rename`, and store the reusable `ended`/`error` closures on `WebMediaEntry` instead of calling `.forget()` on every `play()`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-54: Missing or corrupt non-looping Lottie animations spin the player at 60 FPS and never fire `MediaEnded`
- **Where:** `crates/render/src/media.rs:889-926`
- **What is wrong:** `MediaDriver::tick_lottie` requests continuous repaints for every non-looping Lottie object until `lottie_natural_end_ms` is reached, **but when a Lottie file is missing or corrupt, `lottie_natural_end_ms` stays `None` forever** (`media.rs:902-921`), keeping the UI spinning at 60 FPS and stalling any trigger waiting on `when media completes`.
- **What a user would notice:** A slide whose Lottie JSON file is corrupt or missing drains battery at 60 FPS forever and never fires its "When media completes" trigger.
- **Suggested fix:** Expose `lottie_failed(src) -> bool` on `MediaCache` so `MediaDriver` stops requesting repaints and immediately marks failed Lottie objects ended (matching audio/video failure handling).
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-55: Heavy single-weight system fonts like Impact fail to load, and `print.rs` never closes the popup document stream
- **Where:** `crates/media/src/system_fonts.rs:255-268`, `apps/coursecraft-player/src/print.rs:28-38`
- **What is wrong:** `SystemFontIndex::resolve_face` (`system_fonts.rs:255-268`) asks for `weight = 400` when `bold == false`, **returning `None` if the closest face in the family has `|weight - 400| > 250`**—so single-weight display fonts like **Impact** (`weight = 900`) or ultra-thin fonts (`weight = 100`) fail to load in normal text and silently fall back to Inter! Also, `print_element_html` (`print.rs:28-38`) calls `doc.open()` and `doc.write_str_1(&doc_html)` without `doc.close()`, leaving the print popup's loading spinner active and skipping external stylesheets before `popup.print()`.
- **What a user would notice:** Selecting installed display fonts such as Impact renders plain Inter on the canvas, and clicking Print Certificate / Print Results in Firefox or Safari can open a blank or perpetually loading print preview.
- **Suggested fix:** Remove the `<= 250` weight cutoff when a font family has no closer face (always returning the closest available face in that explicitly chosen family), and call `doc.close()` before `popup.print()` in `print.rs`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-56: Non-finite float clamping and minor validation checks (`Clock.spokes`, open `Path.fill_style`, `cue_points`) disagree with `course-model.md`, and two crate roots omit 3 required clippy lints
- **Where:** `crates/course/src/model.rs:1326-1332, 1567-1573, 2340-2357`, `crates/course/src/validate.rs:2208-2221, 3477-3496, 3902-3915`, `apps/coursecraft-cli/src/lib.rs:4`, `xtask/src/main.rs:14`
- **What is wrong:** `clamp_opacity(-Inf)` returns `0.0` instead of `1.0` (`course-model.md:273`), `finite_clamp(+Inf, -200.0, 200.0, 0.0)` returns `-200.0` instead of `0.0` (`model.rs:1568`), `validate.rs` checks `StateExtraKind::Path`'s `fill_style` twice while allowing `fill_style` on open paths and skipping `Clock.spokes` (`{1,2,3,4,8}`) and `cue_points` ID/count checks, and `apps/coursecraft-cli/src/lib.rs:4` plus `xtask/src/main.rs:14` omit `clippy::unimplemented, clippy::todo, clippy::unreachable` from `#![deny(...)]`.
- **What a user would notice:** Hand-edited or generated `course.json` files with invalid clock-transition spoke counts, open-path gradient fills, or duplicate cue IDs pass `validate` unchecked.
- **Suggested fix:** Check `!value.is_finite()` in `clamp_opacity` and `finite_clamp` (and fix `+Inf` in `safe_clamp`), add the missing open-path `fill_style`, `Clock.spokes`, and `cue_points` checks (while removing the duplicate `check_fill_style` call at `validate.rs:3494`), and add the three missing `clippy` lints to both crate roots.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### B-57: Test harnesses `mock-lrs` and `mock-lms` reject `showcase` WAV audio / `reference` course and hide SCORM `undefined`-argument bugs
- **Where:** `xtask/src/mock_lrs.rs:207-211, 420, 449-467`, `xtask/mock-lrs/index.html:52-55`, `xtask/mock-lms/index.html:299-330`
- **What is wrong:** `mock-lrs` returns HTTP 404 on `.wav`, `.ttf`, `.otf`, `.webp`, `.gif`, and `.txt` files (`examples/showcase`'s `chime.wav` 404s!), rejects `course=reference` even though `xtask package-example` builds it, and turns `+` into spaces in URL paths. Meanwhile `xtask/mock-lms/index.html:300` converts `undefined` and `null` SCORM arguments into `""` before calling `StrictScorm12` / `StrictScorm2004`, hiding real `201 Invalid Argument` bugs during local testing.
- **What a user would notice:** Running `cargo xtask mock-lrs` fails to play `chime.wav` in the showcase course and refuses to launch the reference course, while `mock-lms` lets invalid `LMSInitialize()` calls pass silently.
- **Suggested fix:** Add `"reference"` and standard media/font MIME types to `mock_lrs.rs` (keeping `+` literal in URL paths), and pass `"undefined"`/`"null"` sentinel tokens into `mock-lms`'s `engine.dispatch` instead of coercing them to `""`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---
