# M52 plan: High-severity bugs from the Carbon review

Source: the Gemini 4 Carbon code review of 2026-11-29 (`Output/carbon-review-2026-11-29.md`). Each item below is copied from that report.

> **Reviewer notes (override the plan):**
> - The review is not proven. **Before fixing any item, confirm it in the current code** (line numbers may have moved). If an item is wrong, already fixed or not reproducible, skip it and say so in the step's notes and in the report. Never "fix" working code to match the review.
> - Fix the root cause with the smallest safe change. **No new features and no refactors** beyond what a fix needs (a refactor milestone comes later).
> - Every fix gets a regression test in the same step (a test that would fail without the fix), unless the item is native-OS-only code that cannot run in tests; then say so.
> - Runtime (player) behaviour changes update `docs/spec/triggers.md` in the same step. Editor UI changes follow `docs/ui/`.
> - Keep all CourseCraft rules: never crash, everything is a command, one runtime, layering, wasm stays working, clean-room.
> - Group related items into one step where they touch the same files; aim for 10–16 steps.
> - Items held for the owner's decision are NOT in this plan (B-07 SCORM href encoding, B-39 runtime spec disagreements, B-42 web object sandbox). Do not touch them. B-19 is already fixed.
> - Native video items (B-11 macOS, B-12 Windows) are in the `coursecraft-video-native` crate, the only crate allowed `unsafe`; Windows code can only be compile-checked here, so keep changes minimal and clearly reasoned.

## Items

#### B-01: Editing video, audio, or image settings in the Inspector wipes out cues, captions, trim, crop, or outline
- **Where:** `crates/ui-egui/src/properties.rs:9774-9802, 9852-9880, 11800-11810, 11874-11885`, `crates/ui-egui/src/lib.rs:3421-3432, 3698-3708`, `crates/ui-egui/src/alt_text.rs:616-628`
- **What is wrong:** `object.update` replaces the entire `ObjectKind` enum when `"kind"` is passed, yet seven UI call sites construct a partial `"kind"` JSON object containing only two or three fields:
  ```rust
  "kind": {
      "type": "video",
      "src": props.media_src.trim(),
      "autoplay": props.media_autoplay,
  }
  ```
  Toggling Video Autoplay or editing Video Src wipes all `cues`, `captions`, `trim`, `volume`, and `poster`; toggling Audio Autoplay wipes `captions`, `trim`, and `volume`; editing Image Alt text wipes `crop`, `outline`, and `shape`; picking an Image Shape wipes `crop` and `outline`; replacing an image or applying AI alt text wipes `outline` and `shape`.
- **What a user would notice:** Checking "Autoplay" on a video or typing alt text on a cropped, outlined image immediately erases the video's cue points, captions, and trim or resets the image's crop and border.
- **Suggested fix:** Serialize the existing `obj.kind` to `serde_json::Value` first, mutate only the changed field (`autoplay`, `src`, `alt`, or `shape`), and pass that complete `kind` object to `object.update` (as `show_media_volume_row` already does via `update_media_kind_field`). Alternatively, support field-level patches inside `object.update` in `coursecraft-engine`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-02: Clicking another slide while typing on the canvas throws away the typed text, and Save ignores active canvas typing
- **Where:** `crates/ui-egui/src/canvas.rs:7175-7186, 7467-7476`, `crates/ui-egui/src/lib.rs:5305-5315, 5802-5808`, `crates/ui-egui/src/doc_tabs.rs:138`
- **What is wrong:** The Slides panel and document tabs run before the Canvas in each frame and change `editor.selection.slide`; when `draw_inline_edit` runs next, it cancels instead of committing:
  ```rust
  if edit.slide != editor.selection.slide {
      cancel_inline_edit(editor);
      return;
  }
  ```
  In addition, `Ctrl+S` is skipped while `inline_edit.is_some()` (`lib.rs:5306`), and clicking Ribbon **Save**, **File**, **Preview**, or **Publish** never flushes `inline_edit` before saving or previewing.
- **What a user would notice:** Typing a paragraph into a text box on the slide and then clicking another slide—or clicking Save—discards or omits everything typed since double-clicking the box.
- **Suggested fix:** Commit `inline_edit` against its recorded `(edit.slide, edit.object)` whenever `edit.slide != editor.selection.slide` instead of cancelling it, and flush `commit_inline_edit` before handling `Ctrl+S`, Ribbon Save, File menu actions, Preview, and Publish.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-03: Typing in Inspector, Question, Notes, or States fields and clicking another object or panel loses the edit
- **Where:** `crates/ui-egui/src/properties.rs:750-783`, `crates/ui-egui/src/question.rs:164-177`, `crates/ui-egui/src/states.rs:68-99`, `crates/ui-egui/src/dock.rs:593-614`, `apps/coursecraft/src/main.rs:3052-3061`
- **What is wrong:** Panel text fields buffer edits locally until `Enter` or `lost_focus()`. Because Canvas and Slides update `editor.selection` earlier in the frame, `sync()` sees the new selection first and overwrites every buffer before `TextEdit` renders to notice focus was lost:
  ```rust
  self.last_synced_selection = selection.clone();
  ...
  self.slide_title = slide.title.clone();
  self.slide_notes = slide.notes.clone();
  ```
  Switching dock tabs (`Notes` → `Timeline`) also stops rendering the unfocused `TextEdit`, and clicking the OS window close button checks `self.project.is_dirty(...)` (`main.rs:3055`) before any buffer is committed.
- **What a user would notice:** Typing slide notes, a question prompt, or an object property and then clicking another object on the canvas or closing the window silently loses the typed text without warning.
- **Suggested fix:** Before `PropertiesState::sync`, `QuestionState::sync`, `StatesState::sync`, dock tab switches, or window-close checks overwrite or skip buffers, compare any dirty buffered field against the previously synced `(slide, object)` and dispatch its update command first.
- **Severity:** High | **Effort:** Medium | **Confidence:** Sure

#### B-04: Undo after removing background audio permanently deletes slide triggers that targeted that audio
- **Where:** `crates/engine/src/commands/mod.rs:182-191`, `crates/engine/src/commands/course.rs:359-379`, `crates/engine/src/lib.rs:532-571`
- **What is wrong:** `course.set_background_audio` is registered with `UndoScope::CourseHeader`, which snapshots only top-level header fields and ignores `scenes` and `banks`, even though clearing background audio deletes slide triggers across `scenes` and `banks`:
  ```rust
  scope: UndoScope::CourseHeader,
  ...
  for slide_id in &slide_ids {
      super::remove_dangling_triggers(s, slide_id, &needles);
  }
  ```
- **What a user would notice:** Removing course background audio and immediately pressing Undo brings the audio track back, but every slide trigger that paused, played, or adjusted that background audio is gone forever.
- **Suggested fix:** Change `course.set_background_audio` in `REGISTRY` from `UndoScope::CourseHeader` to `UndoScope::FullCourse`, and extend the `n72_clearing_background_audio_removes_its_triggers` test to call `s.undo()` and verify deleted triggers return.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-05: Changing only uppercase/lowercase on a non-English media filename deletes the file on macOS and Windows
- **Where:** `crates/format/src/folder.rs:529, 681, 742, 779`
- **What is wrong:** Project-folder saving uses `to_ascii_lowercase()` to detect case-only renames on case-insensitive filesystems (APFS on macOS, NTFS on Windows):
  ```rust
  .filter(|rel| rel.starts_with("media/") && !wanted.contains(&rel.to_ascii_lowercase()))
  ```
  Non-ASCII letters are left unchanged (`'Ü'.to_ascii_lowercase() == 'Ü' != 'ü'`). Renaming `media/Über.png` to `media/über.png` writes `über.png` onto the same underlying file on APFS/NTFS, and `delete_unused` then removes `media/Über.png`—unlinking the file that was just saved.
- **What a user would notice:** Saving a folder project after changing the letter case of an accented media filename (such as `Über.png` to `über.png`) deletes the media file from disk on macOS and Windows.
- **Suggested fix:** Before unlinking `path` in `delete_unused`, verify whether `path` resolves to the same filesystem entry as any currently wanted media file (`same_file` / canonical file identity or `exists_exact`), and fold Unicode case consistently when matching case-twins.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-06: Saving from an attached AI agent to a normal folder or `.json` file silently drops all course media
- **Where:** `apps/coursecraft/src/main.rs:2728-2731, 2880-2942`
- **What is wrong:** In `EditorHostAdapter::save`, `control_save_is_folder` only treats a target path as a project folder if it ends in `.ccraft-folder` or is already the currently open folder:
  ```rust
  pub(crate) fn control_save_is_folder(target: &Path, project: &Project) -> bool {
      let is_open_folder = project.folder.is_some() && project.path.as_deref() == Some(target);
      is_open_folder || has_extension_ignore_ascii_case(target, coursecraft_format::FOLDER_EXTENSION)
  }
  ```
  Saving to any regular directory (`/path/to/my-course`) or `.json` file writes only `course.json`, discards `self.editor.used_media()`, clears `self.project.folder = None`, and marks the window clean (`saved_revision = revision`).
- **What a user would notice:** Asking a connected AI assistant to save an open course to a new folder or `course.json` clears the unsaved-changes dot while dropping every image, audio clip, video, and font from the saved output.
- **Suggested fix:** Match `HeadlessHost::save`: save any directory target (and `.ccraft-folder`) via `files::save_folder_to_arc`, and when saving to a `.json` file, write sibling `media/` atomically alongside `course.json`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-08: LTI 1.3 final grade is lost if the learner closes the browser tab while a score request is in flight
- **Where:** `apps/coursecraft-player/src/lti.rs:126-134`, `crates/lms/src/lti.rs:192-199, 231-247`
- **What is wrong:** On the frame a learner finishes a quiz, `LtiClient::pump` moves `pending` into `in_flight` and starts a normal non-`keepalive` `ehttp::fetch`. If the learner closes the tab on the "Course complete" screen before that HTTP call finishes, `pagehide` calls `flush_keepalive`, which calls `take_pending()`—returning `None` whenever `in_flight.is_some()`:
  ```rust
  pub fn take_pending(&mut self) -> Option<GradeReport> {
      if self.in_flight.is_some() {
          return None;
      }
      self.pending.take()
  }
  ```
  In addition, `mark_failed` sets `self.retried = true` and never resets it after a later score succeeds (`crates/lms/src/lti.rs:241`), robbing later grade updates in the same session of their retry attempt.
- **What a user would notice:** A learner who finishes an LTI quiz and immediately closes the browser tab can end up with no grade recorded in Canvas, Moodle, or Blackboard.
- **Suggested fix:** In `flush_keepalive`, re-send `in_flight` (as well as any newer `pending` report) via `fetch(..., { keepalive: true })` since LTI AGS score posting with a monotonic timestamp is idempotent, and reset `self.retried = false` whenever a new grade supersedes or completes a previous report.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-09: LTI 1.3 server sends platform OAuth2 tokens to untrusted gradebook URLs and follows symlinks outside the course folder
- **Where:** `apps/coursecraft-lti/src/server.rs:457-466, 676-683, 808-828`
- **What is wrong:** First, `post_score` posts to whatever `ags.lineitem` URL arrived in the launch JWT without checking that its scheme is `https` or that its origin matches the configured LMS platform, and `ureq::post(url)` follows HTTP `301`/`302`/`307`/`308` redirects while forwarding `Authorization: Bearer <token>`:
  ```rust
  if let Some(token) = bearer {
      request = request.header("Authorization", &format!("Bearer {token}"));
  }
  let mut response = request.config().timeout_global(Some(NETWORK_TIMEOUT))...
  ```
  Second, `serve_file` (`server.rs:457-466`) checks `clean_relative_path` lexically and calls `fs::read(&full_path)` without canonicalizing against `self.course_dir`, serving arbitrary host files if a symlink exists in `course_dir`.
- **What a user would notice:** A misconfigured or hostile LTI claim or redirect could leak the server's LMS gradebook access token or probe internal network hosts, and a symlink inside the served course folder can expose host files over HTTP.
- **Suggested fix:** Validate that `ags.lineitem` uses `https://` (allowing `http://` only for loopback in local tests) and shares the configured platform/token origin, set `.max_redirects(0)` on `ureq` requests carrying Bearer tokens, and canonicalize `full_path` inside `serve_file` to verify `Path::starts_with(&canonical_course_dir)`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-10: Custom AI base URL check can be bypassed with a backslash, leaking API keys over unencrypted HTTP
- **Where:** `crates/ai/src/lib.rs:342-383, 797-838`
- **What is wrong:** `check_base` permits `http://` only when `host_of` reports `localhost` or loopback, but `host_of` splits authority only on `['/', '?', '#']` (omitting `'\\'`) and takes the substring after `'@'`:
  ```rust
  let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
  ...
  let after_user = match authority.rsplit_once('@') {
      Some((_user, host)) => host, ...
  ```
  For `http://evil.com\@localhost`, `host_of` returns `"localhost"` (passing `check_base`), while WHATWG/HTTP URL parsers treat `\` as a path separator and send the cleartext `Authorization: Bearer <api_key>` request to `evil.com` with path `/@localhost/...`. Also, `excerpt()` (`lib.rs:829-838`) does not pass HTTP error bodies through `redact_keys` when providers echo invalid keys back in error JSON.
- **What a user would notice:** A crafted custom AI endpoint URL (for instance copied from untrusted setup instructions) can send the author's OpenAI, Anthropic, or ElevenLabs API key in plain text to an external server, and provider errors can echo the raw key in error dialogs.
- **Suggested fix:** Reject any `base_url` containing `'\\'` or userinfo (`'@'`) in `check_base` (or parse the URL with the exact `http::Uri` parser used by `ureq` and inspect `uri.authority()`), and wrap `excerpt(body)` output with `redact_keys` before building `AiError::Http`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-11: macOS video decoder reads past stack memory, casts unaligned buffers, and aborts the app on bad MP4 tracks
- **Where:** `crates/video-native/src/lib.rs:460-518, 597-603, 654-663, 754-777, 832-896, 1117-1126, 1771-1784`
- **What is wrong:** `crates/video-native` (the workspace's lone `unsafe` crate) has several FFI safety defects on macOS:
  1. Line 1123 reads **44 bytes** (`size_of::<AudioStreamBasicDescription>() + 4`) from a **40-byte** stack struct (`AudioStreamBasicDescription`), an immediate 4-byte out-of-bounds read in Rust `unsafe` code:
     ```rust
     let asbd_bytes = unsafe {
         std::slice::from_raw_parts((&raw const asbd).cast::<u8>(), std::mem::size_of::<AudioStreamBasicDescription>() + 4)
     };
     ```
  2. Line 599 casts `Vec<u8>::as_mut_ptr()` (1-byte aligned) to `*mut AudioBufferList` (8-byte pointer alignment UB) and leaks the retained `CMBlockBuffer` because `block_buffer_out` is passed as `ptr::null_mut()`.
  3. Lines 460–518, 832–896, and 1771–1784 call `AVAssetReaderTrackOutput` / `AVAssetWriterInput` without Objective-C exception catching, ignore `let _ = reader.startReading()` before calling `copyNextSampleBuffer()`, and ignore `CVPixelBufferLockBaseAddress`'s return code—any of which raises an uncaught `NSInvalidArgumentException` / `NSInternalInconsistencyException` that aborts the entire CourseCraft process.
- **What a user would notice:** Importing, previewing, or exporting a course with an unusual or slightly corrupted MP4 file on macOS can crash CourseCraft instantly to the desktop.
- **Suggested fix:** Pass `std::mem::size_of::<AudioStreamBasicDescription>()` (40 bytes) without `+ 4`, allocate `AudioBufferList` storage with `#[repr(C, align(8))]` and release the returned `CMBlockBuffer` via `CFRelease`, check `reader.startReading()` and `CVPixelBufferLockBaseAddress(...) == kCVReturnSuccess` before touching buffers, and validate `formatDescriptions` / `canAddOutput` / `canAddInput` (or wrap AVFoundation setup in `objc2::exception::catch`).
- **Severity:** High | **Effort:** Medium | **Confidence:** Sure

#### B-12: Windows video export corrupts desktop COM state for file dialogs, and moving `VideoFile` across threads is unsound
- **Where:** `crates/video-native/src/lib.rs:318, 1162-1206, 2726-2727, 2787, 2834-2844`
- **What is wrong:** On Windows, `MfGuard::init()` tracks `uninit_com` (set to `false` when the UI thread already initialized STA COM via `RPC_E_CHANGED_MODE`), **but `WindowsWriter::new` calls `std::mem::forget(guard)` (`line 2787`) and `finish`/`Drop` unconditionally call `CoUninitialize()` (`lines 2834, 2844`)**:
  ```rust
  std::mem::forget(guard);
  ...
  let _ = MFShutdown();
  CoUninitialize();
  ```
  In addition, `unsafe impl Send for VideoFile {}` (`line 318`) allows a `VideoFile` created on one thread to drop on another thread, calling `CoUninitialize()` on the wrong OS thread.
- **What a user would notice:** Exporting an MP4 video on Windows can uninitialize the UI thread's COM apartment, causing subsequent Open/Save file dialogs or drag-and-drop in the editor to fail or crash.
- **Suggested fix:** Store `MfGuard` as a field inside `WindowsWriter` so `Drop` only calls `CoUninitialize()` when `guard.uninit_com` is `true`, and either remove `Send` from `VideoFile` (`crates/playback` already opens `VideoFile` inside the worker thread) or initialize MTA COM per worker thread rather than tying thread-affine `CoUninitialize` to `VideoFile::drop`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-13: Web player stack-overflows and crashes when JavaScript triggers loop `setVar` or `jump` calls
- **Where:** `apps/coursecraft-player/src/session.rs:200-212`, `apps/coursecraft-player/src/web_object.rs:276-363`
- **What is wrong:** `coursecraft-logic` caps trigger chains at 1,024 steps inside one `Player::handle` call, **but `run_javascript` executes outside `Player::handle` and recursively calls `sequence_input` with no depth limit and an uncapped `inputs` vector**:
  ```rust
  if matches!(e, Effect::RunJavaScript { .. }) { ... } // recurses via run_js_effects -> sequence_input
  ```
  If Slide A runs JS calling `player.jump("slide_b")` and Slide B runs JS calling `player.jump("slide_a")` (or `when variable changes` triggers JS calling `player.setVar(...)`), mutual recursion overflows the 1 MiB WebAssembly call stack (`RuntimeError: unreachable`).
- **What a user would notice:** A course with an accidental loop in a `RunJavaScript` trigger or Web Object `postMessage` script freezes and crashes the published course player in the browser.
- **Suggested fix:** Convert `sequence_input` + JS effect dispatch from mutual recursion into an iterative queue loop with a per-turn JS dispatch ceiling (e.g., 64 JS executions per frame) and cap the `inputs` vec collected during a single `Function` call (e.g., 1,024 entries), emitting `Effect::Warning` when exceeded.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-14: Emphasis animations freeze mid-motion forever when a slide or layer timeline finishes
- **Where:** `crates/logic/src/lib.rs:278-308`
- **What is wrong:** When a slide or layer reaches `duration_ms`, its clock clamps at `duration_ms` (`timeline_over == true`). `sample_timed_anim_fields` skips `entrance` and `exit` when `timeline_over` is true, **but forgets `!timeline_over` on the `emphasis` loop**:
  ```rust
  if !exit_running && !timeline_over && let Some(ent_anim) = entrance { ... }
  // Emphasis plays over whatever the entrance or exit is doing.
  for e in emphasis {
      ...
      if clock_ms < e.start_ms || clock_ms >= end { continue; }
  ```
  Any emphasis whose pass extends past `duration_ms` (such as a 1-second pulse starting at 4.5s on a 5s slide, which validation allows) satisfies `clock_ms < end` forever at `5000 ms`, violating `docs/spec/triggers.md:536` (*"nothing persists after it"*).
- **What a user would notice:** An object with a pulse, blink, spin, or teeter animation near the end of a slide gets permanently stuck faded, tilted, or scaled once the timeline finishes.
- **Suggested fix:** Wrap the `for e in emphasis` loop in `if !timeline_over { ... }` so all emphasis transforms revert cleanly to rest when the owning timeline ends.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-15: Clicking "Retry Quiz" from a question slide re-opens that question with its "Incorrect" layer still stuck on screen
- **Where:** `crates/logic/src/run.rs:4962-5009`
- **What is wrong:** In `Action::RetryQuiz`, `self.save_current_slide()` and `self.entered = false` are only executed before `saved_slides.remove(id)` when `!self.course.banks.is_empty()`:
  ```rust
  if !self.course.banks.is_empty() {
      if self.entered {
          self.note_timeline_completed();
          self.save_current_slide();
      }
      ...
      self.entered = false;
  }
  for id in &question_ids { self.st.saved_slides.remove(id); }
  ...
  self.enter_slide(idx, q, out);
  ```
  When `course.banks` is empty, `self.entered` remains `true`, so `self.enter_slide(idx, ...)` runs `self.save_current_slide()` *after* `saved_slides` was cleared—writing the current question's ended clock and visible `incorrect` layer right back into `saved_slides` if `revisit` is `resume`.
- **What a user would notice:** Clicking a "Retry Quiz" button placed on a single-question quiz or final question slide's feedback layer restarts the quiz with the "Incorrect" popup still covering the question.
- **Suggested fix:** Run the `if self.entered { self.note_timeline_completed(); self.save_current_slide(); self.entered = false; }` leave step unconditionally before clearing `saved_slides` for `question_ids`, regardless of whether `course.banks` is empty.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-16: Question-bank slides cannot be assigned a Slide Master
- **Where:** `crates/engine/src/commands/slide.rs:666-688`
- **What is wrong:** Despite the comment on line 666 (*"Scene slides and question-bank slides take a master"*) and the mutation loop on lines 674–688 chaining `s.course.banks`, the guard on line 668 checks `s.course.play_slide(id).is_none()`, which searches `scenes` only:
  ```rust
  for id in &slides {
      if s.course.play_slide(id).is_none() {
          return Err(EngineError::NotFound(format!("slide {id:?} does not exist")));
      }
  }
  ```
- **What a user would notice:** Trying to pick or change a Slide Master layout on any slide inside a Question Bank fails with a "slide does not exist" error.
- **Suggested fix:** Change the existence check in `slide_set_master` to accept both `s.course.play_slide(id).is_some()` and `s.course.bank_slide(id).is_some()`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-17: Portable Windows builds cannot connect AI agents (`--attach` and `cli editor` look in the wrong folder)
- **Where:** `crates/control/src/server.rs:371-389`, `apps/coursecraft/src/prefs.rs:602-637`, `apps/coursecraft/src/main.rs:3744-3747, 3806-3809`
- **What is wrong:** Every Windows portable zip ships `portable.txt` next to `coursecraft.exe`, causing the desktop app (`prefs::config_location`) to write `control.json` into `<exe_dir>\CourseCraftData\control.json`. However, `coursecraft.exe mcp --attach` and `coursecraft.exe cli editor` call `coursecraft_control::default_config_dir()`, which ignores `portable.txt` and always reads `%APPDATA%\CourseCraft\control.json`:
  ```rust
  pub fn default_config_dir() -> Option<PathBuf> {
      #[cfg(target_os = "windows")]
      { std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("CourseCraft")) }
  ```
- **What a user would notice:** Users running the portable Windows download who follow **Help ▸ Connect an AI agent** always get "CourseCraft isn't reachable" even while CourseCraft is open right in front of them.
- **Suggested fix:** Centralize config-directory resolution (including checking `portable.txt` beside `std::env::current_exe()` and writable `CourseCraftData`) inside `coursecraft_control::default_config_dir()` and call that single function from `prefs.rs`, `coursecraft-cli`, and `coursecraft-mcp`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-18: MCP server replies with errors to standard client notifications, breaking cancellation in strict MCP clients
- **Where:** `apps/coursecraft-mcp/src/lib.rs:99-105, 207-215`
- **What is wrong:** `handle_message` defaults a missing `"id"` to `Json::Null` and only ignores `"notifications/initialized"`, returning `-32601 Method not found` with `"id": null` for every other notification (`notifications/cancelled`, `notifications/roots/list_changed`), while returning `None` (hanging forever) if a request *has* an `"id"` but lacks `"method"`:
  ```rust
  let id = req.get("id").cloned().unwrap_or(Json::Null);
  let method = req.get("method").and_then(Json::as_str)?;
  match method {
      "notifications/initialized" => None,
      ...
      _ => Some(serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": ... })),
  ```
- **What a user would notice:** Cancelling an AI tool call or changing workspace roots in Claude Code, Cursor, or Codex triggers JSON-RPC protocol errors because CourseCraft sends an illegal error reply to a one-way notification.
- **Suggested fix:** Check `req.as_object()` first; if the message has no `"id"` key (a JSON-RPC 2.0 notification), never emit a response; if it has an `"id"` key and `"method"` is missing or non-string, return `-32600 Invalid Request`.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

#### B-20: CLI `import-xliff` / `import-questions` can overwrite the input course, `batch` drops media for renamed `.json` files, and `CourseCraft cli batch --publish` fails in desktop builds
- **Where:** `apps/coursecraft-cli/src/lib.rs:453-463`, `apps/coursecraft-cli/src/batch.rs:188-190, 231-265, 508`, `apps/coursecraft/src/main.rs:3693-3719`
- **What is wrong:** Three data-safety and packaging bugs hit CLI workflows:
  1. `refuse_input_as_output("dir/course.json", "dir")` compares `/abs/dir` against `/abs/dir/course.json`, finds them unequal, and overwrites `dir/course.json` in place despite `docs/cli.md` promising to refuse the input's folder.
  2. `batch::load` (`batch.rs:231-265`) sets `media: Vec::new()` whenever a `.json` file is not literally named `course.json`:
     ```rust
     } else if path.file_name().is_some_and(|n| n == "course.json") { ... } else { None };
     ```
  3. `cli_with_player` (`apps/coursecraft/src/main.rs:3694`) injects the bundled player only when `args.get(1) == Some("publish")`, not for `batch --publish`, and calls `Cli::parse_from` (which calls `process::exit` on `--help` or bad flags, leaking `/tmp/coursecraft-player-<pid>`).
- **What a user would notice:** Running `import-xliff dir/course.json ... -o dir` overwrites the source course, `batch` loses all media on `lesson1.json`, and `CourseCraft cli batch ... --publish` always errors in the installed desktop app.
- **Suggested fix:** Compare `resolve_for_compare(&course_file(out)) == input_file` in `refuse_input_as_output`, load and save sibling `media/` for all `.json` courses in `batch.rs`, and inject the embedded player (only when `player_bundle::has_player()`) for `batch` runs using `Cli::try_parse_from` so the temp folder is always cleaned up.
- **Severity:** High | **Effort:** Small | **Confidence:** Sure

---
