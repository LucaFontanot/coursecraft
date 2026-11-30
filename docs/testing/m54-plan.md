# M54 plan: Improvements to existing features from the Carbon review

Source: the Gemini 4 Carbon code review of 2026-11-29 (`Output/carbon-review-2026-11-29.md`). Each item below is copied from that report.

> **Reviewer notes (override the plan):**
> - The review is not proven. **Before fixing any item, confirm it in the current code** (line numbers may have moved). If an item is wrong, already fixed or not reproducible, skip it and say so in the step's notes and in the report. Never "fix" working code to match the review.
> - Fix the root cause with the smallest safe change. **No new features and no refactors** beyond what a fix needs (a refactor milestone comes later).
> - Every fix gets a regression test in the same step (a test that would fail without the fix), unless the item is native-OS-only code that cannot run in tests; then say so.
> - Runtime (player) behaviour changes update `docs/spec/triggers.md` in the same step. Editor UI changes follow `docs/ui/`.
> - Keep all CourseCraft rules: never crash, everything is a command, one runtime, layering, wasm stays working, clean-room.
> - Group related items into one step where they touch the same files; aim for 10–16 steps.
> - Items held for the owner's decision are NOT in this plan (B-07 SCORM href encoding, B-39 runtime spec disagreements, B-42 web object sandbox). Do not touch them. B-19 is already fixed.
> - These improve features that already exist. Do not add new features, settings or UI beyond what each item describes.

## Items

#### I-01: Opening or replacing a project leaves stale Versions-dialog paths, cached video durations, and font statuses from the previous project
- **Where:** `crates/ui-egui/src/lib.rs:1157, 1195, 1504, 2258-2350`
- **What could be better:** `Editor::replace_course` resets ~30 fields manually on the ~135-field `UiState` struct and forgets `self.ui.versions` (still pointing at the previous project's `.ccraft` path and snapshot list!), `self.video_durations` (`HashMap<String, u32>`), and `self.font_facts`:
  ```rust
  // `replace_course` clears `media_cache` and `media_library`,
  // but leaves `self.ui.versions`, `self.video_durations`, and `self.font_facts` intact.
  ```
- **What a user would notice:** Opening a second project while the Version History window is open still shows—and can restore—snapshots from the first project, and media with the same filename inherits the old project's video duration.
- **Suggested fix:** Split `UiState` into persistent `SessionUiPrefs` (theme, zoom/grid toggles, AI config, dock layout) and per-project `CourseUiState: Default`, replacing the entire `CourseUiState` (plus `video_durations` and `font_facts`) in one assignment inside `replace_course`.
- **Severity:** Medium | **Effort:** Medium | **Confidence:** Sure

#### I-02: Browser (WASM) editor has no unsaved-changes tab-close warning, leaves desktop-only menu items enabled as silent no-ops, and wedges image picking on cancel
- **Where:** `apps/coursecraft/src/main.rs:3440-3465, 3646`, `crates/ui-egui/src/file_page.rs:475-565`
- **What could be better:** Unlike the web player (which registers `pagehide`), the web editor (`main.rs:3646`) never registers a `beforeunload` listener when the course has unsaved edits; File backstage (`file_page.rs:475-565`) leaves **Quit**, **Import Questions from CSV**, and **Export MP4/PDF/Word** clickable on `wasm32` where `EditorHost` drops those requests silently; and cancelling the browser `<input type="file">` dialog never fires `onchange`, leaving `pending_image_pick` stuck until the next pick.
- **What a user would notice:** Closing or refreshing the browser tab in the web editor loses unsaved course work without warning, and clicking Export or Quit in the browser File menu does nothing at all.
- **Suggested fix:** Register a `beforeunload` handler gated on dirty state in `wasm_main`, draw unsupported desktop-only controls disabled with an explanatory tooltip on `wasm32` (per `AGENTS.md` Rule 8), and listen for `cancel` / window focus to clear `pending_image_pick`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-03: Video cue error message calls the slide's 5-second timeline "the video's known duration", confusing authors with longer videos
- **Where:** `crates/engine/src/commands/video_cues.rs:470-475`, `crates/course/src/validate.rs:2902-2910`
- **What could be better:** When an author places a 60-second video on a default 5,000 ms slide and adds a cue at 10 seconds, `video.add_cue` rejects it with wording that blames the video's duration rather than the slide timeline:
  ```rust
  format!("cue time {at_ms} ms is past the video's known duration ({duration} ms)")
  ```
- **What a user would notice:** Adding a cue at `0:10` on a 1-minute video shows a baffling error claiming the video is only `5000 ms` long instead of telling the author to lengthen the slide timeline.
- **Suggested fix:** Reword the error in `video_cues.rs` and `validate.rs` to state clearly that the cue time exceeds the owning slide or layer timeline duration (`{duration} ms`) and suggest lengthening the timeline first.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### I-04: Spellcheck misflags words after a single `%` sign, flags domain names inside URLs/emails, and mis-splits curly apostrophes
- **Where:** `crates/spell/src/lib.rs:120-248`
- **What could be better:** `check_text` skips everything between any two `%` characters even across regular sentences (`"Save 20% on items, 50% off"` skips `"on items"` and then misparses the tail), does not skip `https://...` URLs or `user@domain.com` emails, and treats Unicode typographic apostrophes (`’` U+2019, produced by PowerPoint and Word imports) as word separators so `"don’t"` is split into `"don"` + `"t"` and flagged!
- **What a user would notice:** Imported PowerPoint slides get red spellcheck underlines under every contraction with a curly apostrophe (`don’t`, `it’s`) and every website URL.
- **Suggested fix:** Normalize `’` (`\u{2019}`) to `'` during token scanning in `crates/spell`, only skip `%var%` tokens that satisfy valid variable-token syntax, and skip URL/email spans containing `://` or `@`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-05: Turning off navigation buttons (`show_nav: false`) accidentally disables mouse clicks on Outline menu rows while still allowing Enter/Space
- **Where:** `crates/render/src/player_frame.rs:3072-3095, 3145-3180`
- **What could be better:** In the sidebar Menu tab, `can_navigate` is set to `show_nav && started` (`line 3072`), disabling pointer clicks on every slide row when `player.show_nav` is `false` (hiding the bottom Prev/Next buttons) **even when `player.navigation` is `Free`**—yet keyboard `Enter`/`Space` on the exact same row (`focus.rs`) still jumps!
  ```rust
  let can_navigate = show_nav && started;
  ```
- **What a user would notice:** In a course that hides bottom Prev/Next buttons (`show_nav: false`) in favour of the sidebar Menu, learners cannot click any slide in the Menu with a mouse even though pressing `Enter` on it works.
- **Suggested fix:** Gate Menu-row pointer clicks on `player.navigation` (`Free`, or visited slides under `Restricted`) and `started` rather than `show_nav`, matching keyboard activation in `focus.rs`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-06: Pointer leaving the window mid-drag leaves Sliders and Dials stuck dragging, and cross-slide object IDs collide in text buffers and Web Object iframes
- **Where:** `crates/render/src/view.rs:556, 1593`, `apps/coursecraft-player/src/web_object.rs:56`
- **What could be better:** `SlideView` clears `value_drag` only when `pointer.any_released()` is true (`view.rs:556`), missing `egui::Event::PointerGone` when the cursor leaves the browser iframe or canvas while dragging. Also, `SlideView::text_buffers` (`view.rs:1593`) and `WebObjects::entries` (`web_object.rs:56`) key by `object_id` alone instead of `(slide_id, object_id)`—so two slides with `"web_1"` reuse the old slide's iframe without navigating to the new URL if only `WebSource` differs, and two slides with `"input_1"` share uncommitted text state.
- **What a user would notice:** Dragging a slider off the edge of the player window leaves the slider stuck following the mouse after releasing the button outside, and two slides whose web objects share an ID can display the previous slide's webpage.
- **Suggested fix:** Clear `value_drag` whenever `!i.pointer.primary_down()` (covering `PointerGone`), and key `SlideView::text_buffers` and `WebObjects::entries` by `(slide_id, object_id)`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### I-07: Offscreen layer-filtered slide snapshots omit state extra shapes, live `%var%` text, and scroll-panel children
- **Where:** `crates/render/src/offscreen.rs:628-660`
- **What could be better:** When `render_slide_rgba` is called with non-empty `opts.layers` (such as `coursecraft-cli render --layer feedback` or MCP `render_preview` with `"layers"`), it falls back to `collect_static_items`, which drops `StateExtra` badges, skips `%var%` variable substitution, and skips clipping/offsetting `ScrollPanel` children—diverging from normal `Player`-backed rendering.
- **What a user would notice:** Rendering a slide preview with `--layer` via the CLI or MCP shows raw `%LearnerName%` tokens and misses state badges and scroll-panel layout that appear in the real player.
- **Suggested fix:** Drive layer-filtered `render_slide_rgba` through a temporary `Player` instance with the requested layers shown (just like the default `opts.layers.is_empty()` path already uses `Player`), removing the divergent static-item fallback.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-08: Previewing a single question slide prematurely marks the whole course quiz completed and increments `Quiz.Attempts`
- **Where:** `crates/logic/src/run.rs:668-724`
- **What could be better:** `evaluate_tracking` skips `slides_viewed` completion when `self.preview_subset.is_some()` (`line 670`), **but omits `&& self.preview_subset.is_none()` on `tracking.quiz` (`line 682`)**:
  ```rust
  if let Some(needed) = self.course.tracking.slides_viewed
      && self.preview_subset.is_none() ...
  if let Some(ref q) = self.course.tracking.quiz
      && !self.st.quiz_reported
  ```
  When `tracking.quiz.slide` is `None` ("all questions answered"), previewing a single question slide checks only the 1 slide in `self.slides`, immediately firing whole-course `Score` + `Completion` and bumping `Quiz.Attempts` on submit!
- **What a user would notice:** Previewing a single question from a 10-question quiz immediately triggers course-complete / `Quiz.Attempts = 1` variable triggers as if the entire quiz had been finished.
- **Suggested fix:** Guard the `slide: None` branch of `tracking.quiz` in `evaluate_tracking` when `self.preview_subset` excludes other playable question slides in the course.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-09: Autopilot ("Test course") reports blank titles on question-bank slides, clicks expired off-screen objects, and misses bank `Freeform` / `RunJavaScript` checks
- **Where:** `crates/engine/src/autopilot.rs:1171-1180, 1239-1250, 1444-1477, 1504-1511`
- **What could be better:** `current_slide_id_title` (`line 1505`) and `scan_course_manual_tests` (`line 1446`) search `course.slides()` (`scenes` only), missing drawn `course.banks` slides (reporting `"Pass stuck on ''"` with an empty title and skipping manual-test notices for bank slides). In addition, `is_object_clickable` (`1171-1180`) checks `timing.start_ms` without checking `timing.end_ms` or finished `exit` animations, and `has_timed_trigger` (`1239-1250`) ignores visible layers and `pause_base_timeline`.
- **What a user would notice:** Running **Test course** on a Question Bank quiz reports nameless `''` slides when stuck, wastes attempts clicking objects that already left the timeline, and forgets to warn about JavaScript triggers inside bank slides.
- **Suggested fix:** Look up titles with `course.slide(&id)` and chain `course.banks` in `scan_course_manual_tests`, check `player.sample_object(&obj.id).is_some()` in `is_object_clickable`, and inspect visible layers plus `pause_base_timeline` in `has_timed_trigger`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-10: Logic Guard misses modal-layer traps when `duration_ms == 0` and misses variables only read in `Freeform` `correct_when` conditions
- **Where:** `crates/course/src/logic_guard.rs:343-385, 518-568, 753-768`
- **What could be better:** `is_modal_layer_escapable` (`line 343`) returns `true` whenever `layer.hide_when_timeline_ends` is set—even if `layer.duration_ms == 0`, which `triggers.md:369` explicitly states **never auto-hides**! It also treats base-slide `TimelineEnds` triggers as escapable even when `pause_base_timeline` is `true`, misses variables read inside `Question.correct_when`, and treats `ObjectsIntersect(A, B)` as different from `ObjectsIntersect(B, A)` when checking duplicate triggers.
- **What a user would notice:** Logic Guard fails to warn when a `0 ms` modal layer traps learners forever, and falsely warns that a variable used to grade a Freeform question is "never read".
- **Suggested fix:** Require `layer.duration_ms > 0` for `hide_when_timeline_ends` escapability (and `!layer.pause_base_timeline` for base timeline triggers), walk `question.correct_when` in `collect_condition_reads`, and sort `(a, b)` object pairs in `EventKey::from_event`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-11: `publish --out-dir` leaves stale manifests and old WASM bundles behind, and `.zip` publishing truncates existing archives non-atomically
- **Where:** `apps/coursecraft-cli/src/lib.rs:1428-1450`, `apps/coursecraft-cli/src/batch.rs:451, 624-629`
- **What could be better:** `publish --out-dir` writes files directly on top of an existing directory without removing leftover files from an earlier publish (for example, publishing SCORM 1.2 and then `--standard web` or `lti` into `dist/` leaves `imsmanifest.xml` and old hashed `.wasm` files in `dist/`), and `publish -o out.zip` opens `out.zip` directly via `File::create` instead of writing to a temp file and renaming.
- **What a user would notice:** Re-publishing into an existing output folder leaves old manifests and unused media/WASM files that bloat or confuse LMS uploads, and an interrupted zip publish leaves a half-written corrupt `.zip`.
- **Suggested fix:** Stream zip packages to a `.{name}.tmp-{pid}` sibling file with `sync_all()` before `rename`, and when `--out-dir` already contains `coursecraft-package.json`, remove stale files from the previous package manifest before writing the new build.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-12: `PretendLmsSession::close_and_reopen` starts the player inconsistently when resume is disabled vs enabled
- **Where:** `crates/engine/src/pretend_lms.rs:509-520`
- **What could be better:** On `close_and_reopen`, the `Some(saved)` branch calls `Player::resume` (leaving `started == false` so the caller sends `Input::Start`), whereas the `None` branch calls `Player::new` **and already sends `Input::Start`** (setting `started == true` and discarding those initial `Effect`s).
- **What a user would notice:** Testing "Close & reopen" in the LMS simulator behaves slightly differently on slide-entry audio/triggers depending on whether the course resumed from `suspend_data` or restarted fresh.
- **Suggested fix:** Keep both branches consistent in `close_and_reopen` by returning an unstarted `Player` in both cases and letting the caller dispatch `Input::Start` once to capture slide-entry effects uniformly.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-13: XLIFF import misaligns bullet/paragraph styles on runs-only text boxes and ignores `<target state="needs-translation">` untranslated copies
- **Where:** `crates/format/src/xliff.rs:1033-1038, 1712-1845`
- **What could be better:** First, `set_object_text` (`1726, 1785`) counts old newlines from `text` (which can be `""` on rich-text `runs`-only objects) instead of `current_plain`, misaligning `paragraphs` when applying translations. Second, CAT tools pre-populate untranslated units with `<target state="new">` or `<target state="needs-translation">` containing the English source text; `parse_xliff` treats those as completed translations rather than untranslated units.
- **What a user would notice:** Importing an XLIFF file on styled bullet lists shifts bullets onto the wrong lines, and partially translated `.xlf` files from Crowdin or Lokalise report 100% applied instead of reporting untranslated strings as skipped.
- **Suggested fix:** Count newlines from the effective plain text (`runs` when non-empty, else `text`) before calling `align_paragraphs`, and treat `<target state="new" | "needs-translation" | "needs-l10n">` whose text equals `<source>` as untranslated.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### I-14: PowerPoint import drops line colours on straight `<p:sp>` connector lines because `ShapeKind::Line` reads fill instead of stroke
- **Where:** `crates/pptx/src/lib.rs:4875-4884`
- **What could be better:** When an OOXML `<p:sp>` has `<a:prstGeom prst="line">`, `import_shape` maps it to `ShapeKind::Line`—which CourseCraft renders using `Shape.fill` (`paint.rs`)—**but `import_shape` reads `<a:solidFill>` (empty on PowerPoint lines!) instead of `<a:ln>`**, turning coloured divider lines `#D9D9D9` grey (unlike `<p:cxnSp>`, which already maps `<a:ln>` into `fill`).
- **What a user would notice:** Coloured horizontal and vertical divider lines drawn as shapes in PowerPoint lose their colour and turn pale grey when imported into CourseCraft.
- **Suggested fix:** When `shape_kind == ShapeKind::Line` in `import_shape`, fall back to the resolved `<a:ln>` stroke colour for `fill` just as `import_connector` already does.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-15: CLI and MCP commands have avoidable parity gaps (`prove` standards, `simulate --seed`, `validate` glyph warnings, `Step` `"id"` vs `"command"`, and `--attach` + `--course` conflict)
- **Where:** `crates/control/src/dispatch.rs:137-150, 183-203, 618-639`, `apps/coursecraft-mcp/src/lib.rs:38-54`, `apps/coursecraft-cli/src/lib.rs:395-400, 2043-2049, 2137-2149`
- **What could be better:** `docs/cli.md` promises *"Two routes, same commands"*, yet:
  1. `coursecraft-cli prove --standard lti|web` works, while MCP `prove` rejects `"lti"` and `"web"`.
  2. `coursecraft-cli simulate --seed <n>` supports question-bank draw seeds, while MCP `simulate` hardcodes `0`.
  3. `coursecraft-cli validate` warns on undrawable characters (`undrawable_chars`), while MCP `validate` omits them.
  4. `coursecraft-cli run` requires `"command"` in script JSON (`lib.rs:396`) and rejects `"id"`, whereas MCP `command_batch` requires `"id"`.
  5. Passing both `--attach` and `--course` to `coursecraft-mcp` silently ignores `--attach` instead of rejecting conflicting flags.
- **What a user would notice:** Scripts and AI prompts that work in `coursecraft-cli` fail with schema or flag errors in `coursecraft-mcp` (and vice versa), or silently edit a background file when `--attach` and `--course` are passed together.
- **Suggested fix:** Add a clap `ArgGroup` making `--course`, `--create`, and `--attach` mutually exclusive in `coursecraft-mcp`; accept `"lti" | "web"` in `dispatch_course_prove`, `"seed"` in `preview.run_inputs`, and `#[serde(alias = "id")]` on `Step::command`; and include `undrawable_chars` warnings in `course.validate`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

#### I-16: `snapshot-editor --blank` and `--welcome` require a fake `<course>` path, CLI exit codes mix `1` and `2`, and `AttachedEditor` hides `control.json` parse/permission errors
- **Where:** `apps/coursecraft-cli/src/lib.rs:321-322, 850-853, 1006-1024, 1595-1680`, `apps/coursecraft-mcp/src/backend.rs:50-56`
- **What could be better:** `snapshot-editor --blank -o out.png` errors unless a dummy `<course>` argument is supplied (`required_unless_present = "list_windows"`), only to ignore that argument on line 1034; `render --mode` and `snapshot-editor --theme` return exit code `1` instead of `2` on invalid flags; and `AttachedEditor::call` (`backend.rs:50`) discards `ClientError` even when `control.json` exists on disk.
- **What a user would notice:** Running `coursecraft-cli snapshot-editor --blank -o blank.png` fails demanding a course filename that isn't used, and permission errors on `control.json` mislead users into thinking CourseCraft isn't open.
- **Suggested fix:** Change `<course>` on `SnapshotEditor` to `required_unless_present_any = ["list_windows", "blank", "welcome"]`, standardize CLI bad-argument and I/O errors on exit code `2`, and include the underlying `ClientError` detail when `control.json` exists.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---

#### I-17: Accessibility audit (`Course::audit`) counts disabled triggers, skips input widgets and draggable items, and miscalculates contrast over gradients or hidden shapes
- **Where:** `crates/course/src/audit.rs:344-411, 635-670, 979-1038`
- **What could be better:** `Course::audit()` has three accuracy gaps:
  1. `has_pointer_trigger` (`line 1006`) and `has_pause_or_stop` (`line 1030`) iterate triggers without checking `!trigger.disabled`, so a disabled pause trigger suppresses WCAG 1.4.2 autoplay warnings while a disabled click trigger raises false `decorative-interactive` errors.
  2. `is_interactive` (`line 998`) checks `Button`, `Marker`, and `ScrollPanel`, **omitting `TextEntry`, `Slider`, `Dial`, `Checkbox`, `RadioGroup`, and `object.drag.is_some()`** from label, hit-target-size, and focus-order checks.
  3. `background_under` (`344-411`) ignores `fill_style` (gradients/patterns/pictures), `initial_state == "hidden"`, and `opacity < 1.0`, measuring text contrast against an invisible or overridden solid `fill`.
- **What a user would notice:** Pre-publish Accessibility Check gives a green pass to unlabelled text inputs, sliders, and autoplay videos with disabled pause triggers, while reporting wrong contrast numbers on gradient cards or over hidden shapes.
- **Suggested fix:** Filter `all_triggers` with `!t.disabled` in `audit.rs`, add input widgets and `object.drag.is_some()` (plus interactive `Group.focus_order` and `ScrollPanel.name`) to interactive checks, and skip `initial_state == "hidden"` shapes while returning `Background::Unknown` when `fill_style.is_some()` or `opacity < 1.0` sits under text.
- **Severity:** Medium | **Effort:** Medium | **Confidence:** Sure

---

#### I-18: `MediaCache::video`, `DesktopMediaSource`, and pattern-fill textures grow without eviction across long editing and playback sessions
- **Where:** `crates/render/src/media.rs:416, 580-585`, `crates/render/src/paint.rs:957-985`, `apps/coursecraft-player/src/media.rs:17-60`
- **What could be better:** Still images, SVGs, and animations in `MediaCache` enforce a strict byte ceiling, **but `MediaCache::video` (`media.rs:416`) is excluded from `total_bytes()` (`580-585`) and never evicts textures for videos from earlier slides**. Likewise, `pattern_tile_texture` (`paint.rs:983`) allocates a permanent GPU texture inside `ctx.data` for every `(preset, fg, bg)` colour pair dragged through a colour picker, and `DesktopMediaSource` (`apps/coursecraft-player/src/media.rs:19, 55-60`) caches entire `.mp4` files in RAM forever without size caps or symlink checks.
- **What a user would notice:** Scrubbing colour pickers on patterned shapes or playing a multi-video course on desktop steadily grows GPU and system memory without bound.
- **Suggested fix:** Include `video` texture bytes in `MediaCache` and prune `video` entries not touched in the last N frames, cap `pattern_tile_texture` with a small bounded LRU map instead of unbounded `ctx.data` keys, and enforce `max_entry_bytes` + bounded eviction (plus symlink containment) in `DesktopMediaSource`.
- **Severity:** Medium | **Effort:** Small | **Confidence:** Sure

#### I-19: CLI `.ccraft` saving buffers entire multi-hundred-MB archives in RAM twice instead of streaming to disk like the desktop editor
- **Where:** `apps/coursecraft-cli/src/lib.rs:1706-1716`, `apps/coursecraft-cli/src/batch.rs:486, 521`
- **What could be better:** `write_ccraft_archive` and `batch.rs` call `coursecraft_format::save_project(course, media)`—building the entire `.ccraft` zip inside a `Vec<u8>` in RAM—and then verify it via `Cursor::new(&bytes)` before writing it to disk:
  ```rust
  let bytes = coursecraft_format::save_project(course, media)...;
  coursecraft_format::verify_project(std::io::Cursor::new(&bytes))...;
  write_file_atomic(out, &bytes)
  ```
  `apps/coursecraft/src/files.rs:150` and `crates/control/src/host.rs:525` already stream straight to the temp `File` with `save_project_to` + `verify_project(BufReader::new(file))`.
- **What a user would notice:** Running `coursecraft-cli batch` or `import-pptx` on video-heavy courses uses hundreds of megabytes of extra RAM per course compared to saving in the desktop app.
- **Suggested fix:** Replace `save_project` + `write_file_atomic` in `coursecraft-cli` (`lib.rs` and `batch.rs`) with streaming `save_project_to` onto the sibling temp file, `verify_project` over `BufReader<File>`, `sync_all()`, and `rename`.
- **Severity:** Low | **Effort:** Small | **Confidence:** Sure

---
