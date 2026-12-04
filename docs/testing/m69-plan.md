# M69 Implementation Plan: Close Open Review Items (Bugs, Accessibility, UI/UX, Performance)

- **Author:** Gemini 4 Neon (XHigh) — Planner / Architect
- **Base:** `main` at `0.8.5` (`a76caa2`), branch `m69-open-items`
- **Primary input:** `docs/testing/m69-plan-base.md` (with `docs/bug-hunt/2026-12-01-open-items-0.8.1.md`, `2026-12-01-ui-ux-review-0.8.2.md`, `2026-12-01-neon-uiux-0.8.2.md`)
- **Verification date:** 2026-12-02 (every item 1–49 verified directly against the current `m69` worktree)

---

## 0. Lead decisions (2026-12-02) — these override anything below

**Scope.**
- **Deferred out of M69:** S13 (web IndexedDB autosave), S16 (picture decode off the UI thread), S17 (`N36(c)` clipped web overlays). Also deferred (idea): a "Check course" warning for pictures above 8 MP with a Reduce fix.
- **S15 is reduced:** manual Save / Save As / Save as folder run on a worker thread while a blocking **"Saving…" modal** (spinner, `tl!("Saving…")`, and below it `tl!("You can't edit while the file saves.")`) takes all input until the save finishes, then closes (or shows the error). No edit-during-save, no rollback machinery, no P9 change, no change to autosave, no change to `control_adapter.rs`.
- **Item 37:** durations only (slide, transition, motion path, layer, timer, animation, gallery, timeline). Time-position fields (object Start/End, video cue, Timeline reaches) stay in ms.
- **N118(c):** also gate base `marker_toggled` (not optional).
- **S2 item 4:** allowed write roots are the project's folder, the process's current working folder, and the temp folder.
- **S10 item 23:** `Ctrl+Alt+N` must not fire while a text field has keyboard focus (on some layouts AltGr+N types a letter).

**Two parallel tracks, no shared files.**

| | Track A — agy (worktree `m69`, branch `m69-open-items`) | Track B — Claude (worktree `m69b`, branch `m69-b`) |
|---|---|---|
| Steps | S1, S9, S10, S11, S12, S14 item 44 only, S15 (reduced), and S2 item 5 (`pick_audio` / `pick_player_image` / `pick_resource_file` errors) | S2 items 1–4, S3, S4, S5, S6, S7, S8, S14 items 45–48 |
| May edit | `crates/ui-egui/**` except `find.rs` and `slide_size_dialog.rs`; `crates/render/src/design.rs` only in `crates/render`; `apps/coursecraft/**` except `control_adapter.rs`; `DESIGN.md`; `docs/ui/**`; `docs/testing/m31-report.md` | `crates/{course,format,engine,logic,render (not design.rs),publish,control,lms,lti}/**`; `apps/{coursecraft-cli,coursecraft-player,coursecraft-lti}/**`; `apps/coursecraft/src/control_adapter.rs`; `crates/ui-egui/src/{find.rs,slide_size_dialog.rs}` (tests for them in new files); `docs/spec/**` |
| Must not edit | anything in Track B's list | anything in Track A's list, including `crates/ui-egui/src/lib.rs` |

- **Neither track edits `CHANGELOG.md`.** Track A writes its lines to `docs/testing/m69-changelog-a.md`, Track B to `docs/testing/m69-changelog-b.md`; the Lead merges them.
- New tests go in **new** test files where an existing test file would be shared.
- **Left for the Lead after both tracks merge:** item 49 (`PlayPlan::draw_seed`, `preview.rs`, `states.rs` checkerboard), S2's `crates/ui-egui/src/lib.rs` parts (reuse `referenced_media_keys` in `used_media`; trim at `slide_media` / `referenced_media_srcs`), S4's `docs/ui/shell-panels-dialogs.md:134` note, and `CHANGELOG.md`.

---

## 1. Executive Summary & Scope Hygiene

- **All 49 items from the base plan were verified in the current codebase.**
  - **Most items remain OPEN.** Several are **PARTLY FIXED** (e.g., item 5: `pick_lottie`/`pick_fonts`/`handle_dropped_files` are fixed while `pick_audio` is still open; item 17: `audit.rs` flags pointer-triggered decorative objects while `validate/` does not and `audit.rs` misses `KeyPressed`/links/`Video`; item 30: `primary_button`/`quiet_button_enabled` are fixed and `canvas/inline_edit.rs` has no buttons; item 31: active drag cursors are fixed while hover `Grab` and `table_border_hit` hover are still open; item 36: Course variables empty filter is fixed while Built-in variables/Media Library filtered empty/Spell/Log/Map remain open; item 42: P9 autosave zip write/verify is already threaded while P1 Ctrl+S and P9's `course.clone()` + owner marker remain on the UI thread).
  - **Two false positives in base-plan file pointers were caught and corrected:**
    1. Item 30 (`canvas/inline_edit.rs`): contains zero buttons; its only `.fill(Color32::TRANSPARENT)` (`canvas/inline_edit.rs:1202-1207`) is the transparent `egui::Frame` for the text edit overlay itself — marked **NOT APPLICABLE** for that file.
    2. Item 39 (`anim_panel.rs:629`): `.suffix("×")` is a numeric multiplier sign (`1×`, `2×`) on the Emphasis Repeat `DragValue`, not a close button (both remove buttons at `anim_panel.rs:111-116, 574-579` already use `Icon::Trash`). The actual open Unicode glyph control buttons from Neon UX-17 are in `grid_panel.rs:97` (`"×"`), `properties/shape_text.rs:872,892,912,3194,3202,3211` (`"×"`, `"↑"`, `"↓"`), and `properties/inputs.rs:1023,1032,1040` (`"✕"`, `"↑"`, `"↓"`), which are covered in **S9**.
  - **High-value bonus catches surfaced during verification:**
    - `properties/slide.rs:548-550` has a live `"{slide_count} slides"` bug printing `"1 slides"` (covered in **S9**).
    - `ribbon/mod.rs:401` (`ImportQuestions`) and `ribbon/mod.rs:434` (`ConnectAgent`) share the same missing web-gating as `menu.rs` (item 25), and `apps/coursecraft/src/main.rs:1329` hardcodes `resolve_web_theme` in `web_unsaved_changes_modal` (covered in **S10**).
    - `crates/course/src/media.rs:369` (`visit_object_media`), `crates/publish/src/transcode.rs:287`, `apps/coursecraft-cli/src/lib.rs:1398`, and `crates/ui-egui/src/lib.rs:1444, 4596` share the untrimmed `StateImage` `src` bug with `compose.rs` and `publish/src/lib.rs` (covered in **S2**).
    - `apps/coursecraft-cli/src/lib.rs:2024-2033` duplicates the XLIFF validation error formatting without unit id (covered in **S3**).
    - Four additional `ms` duration fields exist outside the 4 sites listed in item 37 (addressed in Section 2 and **S12**).
- **Plan structure:** **16 numbered steps (`S1`–`S16`)** ordered **low-risk first, performance last**, plus an explicit **`[LARGE]` optional/deferred blueprint (`S17`)** for `N36(c)` so the Lead can keep or drop every `[LARGE]` item independently without untangling routine steps.
- **`[LARGE]` items flagged for Lead keep/drop review:**
  - **S13 `[LARGE]`** — Item 24b: Web editor IndexedDB autosave & crash recovery.
  - **S15 `[LARGE]`** — Item 42: Desktop Ctrl+S off UI thread (`P1`) + `P9` autosave clone elimination.
  - **S16 `[LARGE]`** — Item 43: Desktop picture decode off UI thread (`P2`).
  - **S17 `[LARGE]` (Recommend Defer Out of M69)** — Item 12c (`N36(c)`): Clipping partly clipped web DOM overlays (`<video>`, `<iframe>`).

---

## 2. Owner Decisions, Lead Proposals & Item 37 Architectural Views

### Confirmed Owner Decision — Escape in Inline Text Edit (Item 27 → S10)
- **Applied as directed:** Pressing `Escape` during canvas inline text edit (`crates/ui-egui/src/canvas/inline_edit.rs:2387-2391`) now calls `commit_inline_edit(editor)` instead of `cancel_inline_edit(editor)`.
- Because `commit_inline_edit` (`inline_edit.rs:473-662`) already compares `edit.buffer == edit.original` (skipping undo when unchanged) and commits edits inside a single transaction (`checkpoint` / `commit_transaction`), typed text is kept as one undo step, the object remains selected on the first `Escape`, and a second `Escape` clears selection (`canvas/mod.rs:735-782`).
- Note: The other 5 internal call sites of `cancel_inline_edit` (`inline_edit.rs:2018, 2022, 2027, 2052, 2091`) are defensive bail-outs when the slide/object/rect vanishes mid-edit and **must remain** `cancel_inline_edit`.
- `docs/ui/shell-panels-dialogs.md` (Keyboard section) and existing tests/comments (`u9_navigator_canvas_tests.rs:598-620`, `m39_i_insert_tests.rs:489-502`) are updated in **S10**.

### Lead Proposal 1 — `N118(c)`: Base-Layer Question Choices Blocked by `prevent_base_clicks` (Item 12a → S6)
- **View: STRONG AGREE (with full question-input parity).**
- **Rationale:** Every other base-layer interactive mechanism in `coursecraft-logic` already silently ignores base input while a visible layer sets `prevent_base_clicks: true`: `Input::Click` (`run/mod.rs:2544-2572`), `Input::LinkClicked` (`:485-488`), `Input::SetInputValue` (`:2230-2232`), `Input::ObjectDropped` (`run/intersections_drag.rs:338-341`), and `Player::keyboard_objects()` (`:2631-2684`). Even the renderer's `widget_inert` (`crates/render/src/view.rs:1729-1761`) already disables Fill-in and Matching widgets under `prevent_base_clicks`. Allowing MC/MR/TF/Sequence/Hotspot/DragDrop inputs to mutate base answers beneath a blocking modal layer is inconsistent and violates learner expectations.
- **Architectural detail:** Gate **all 7 question inputs** silently (no warning, matching Click/Input/Draggable) in `coursecraft-logic` (`select_choice`, `text_entered`, `sequence_moved`, `match_selected`, `hotspot_clicked`, `hotspot_marker_removed` in `run/questions.rs`, and `drag_dropped` in `run/intersections_drag.rs`). Expose `pub fn base_clicks_prevented(&self) -> bool` on `Player` (mirroring `base_objects_hidden()`) and gate `question_controls` in `crates/render/src/focus.rs:572,638` plus `open_drop_targets` / `hover_cursor_icon` / drag-item drag start in `crates/render/src/view.rs` so keyboard Tab, DOM a11y, pointer hover cursors, and drag initiation stay 100% consistent with the runtime. (Also gate base `marker_toggled` in `run/mod.rs:2314` if desired for complete base-layer parity — noted in S6.) Document the rule in `docs/spec/triggers.md` in the same step.

### Lead Proposal 2 — `N3`: Lightbox Entry Gets Safe Resume Outcome-Layer Block (Item 12b → S6)
- **View: STRONG AGREE.**
- **Rationale:** `enter_slide_inner` (`crates/logic/src/run/navigation.rs:248-282`) shows an already-answered, locked question's outcome layer (`choice_feedback` from `review_answers`, else `correct_layer`/`incorrect_layer`, else first choice `feedback_layer` matching `answer.correct`) so a returning learner is never stranded on a locked question without feedback or its Continue trigger. `enter_lightbox_slide` (`navigation.rs:396-452`) currently omits that block, creating an arbitrary divergence between normal slide entry and lightbox slide entry.
- **Architectural detail:** Extract one helper `show_locked_question_outcome_layer(&mut self, slide: &Slide, q: &mut Queue, out: &mut Vec<Effect>)` (guarded by `!self.is_reviewing()` and `self.question_locked_on_slide(slide)`), called right after `push_timeline_starts(q, None)` in both `enter_slide_inner` and `enter_lightbox_slide`. Unify `docs/spec/triggers.md` under **Lightboxes** (`:320`) and **Safe resume on answered questions** (`:671`) so both state one rule.

### Lead Proposal 3 — `N36(c)`: Partly Clipped Overlay Is Clipped, Not Hidden (Item 12c → `[LARGE]` / Recommend Defer)
- **View: AGREE in principle, but TAG `[LARGE]` and RECOMMEND DEFERRING OUT OF M69.**
- **Rationale (verified across all callers):**
  - `overlay_screen_rect` (`crates/render/src/compose.rs:1283-1308`) is ONLY used for web DOM overlays: `<video>` (`crates/render/src/media_driver.rs:589` → `crates/playback/src/lib.rs:1042, 2558-2598`) and `<iframe>` web objects (`apps/coursecraft-player/src/web_object.rs:132, 176-190`). Desktop video textures, egui `TextEntry`/`FillIn`/`MatchRow` widgets (`view.rs:1597-1603`), canvas painting (`paint/mod.rs:1073-1079`), and hit testing (`compose.rs:1380-1384`) **already** clip cleanly to `item.clip_rect`.
  - A naive `item.rect.intersect(clip)` fix would be **incorrect**: shrinking CSS `width`/`height` on `<video>` or `<iframe>` rescales/reflows the video or embedded page instead of cropping it.
  - Proper clipping requires returning **both** the unclipped screen rect AND screen-space clip insets (`top, right, bottom, left`), changing the public `MediaBackend::layout_video` trait across 3 crates (`coursecraft-playback`, `coursecraft-render`, `apps/coursecraft-player`), applying CSS `clip-path: inset(Tpx Rpx Bpx Lpx)` (or an `overflow: hidden` wrapper `<div>`), handling the sibling caption `<div>` in `WebBackend::layout_video` (`playback/src/lib.rs:2570-2588`) so captions do not float outside a clipped scroll panel, updating `docs/spec/course-model.md:191` (which currently documents hide-and-show-clipped-poster), and performing real browser visual verification on wasm (not verifiable in headless Rust unit tests alone).
- **Recommendation:** Move `N36(c)` out of M69 per the base plan's explicit escape hatch (*"If this is a large change, Neon says so and it moves out of scope"*). A full implementation blueprint is still provided in **Optional Step S17** in case the Lead chooses to include it.

### Item 37 — Unifying Duration Units to Seconds (Storage Stays `u32` ms) (→ S12)
- **View: AGREE with unifying to seconds (storage stays `u32` ms), WITH TWO REFINEMENTS:**
  1. **Use `min_decimals(1).max_decimals(2)` (display `5.0 s`, `0.5 s`, `0.25 s`), NOT rigid `.fixed_decimals(1)`:**
     - Today `timeline.rs:755-766` uses 1 decimal (`5.0 s`, step `0.1 s`), `anim_panel.rs:376-397,604-623` uses 2 decimals (`0.50 s`, step `0.05 s`), `ribbon/gallery.rs:796-829` uses `.max_decimals(1)` (with a too-coarse `speed(1.0)`), and `slide.rs` / `layers.rs` use `ms`.
     - Rigid 1-decimal formatting rounds common `250 ms` (`0.25 s`) and `750 ms` (`0.75 s`) animation/transition durations to `0.3 s` / `0.8 s`, either misdisplaying authored values or silently truncating them on edit.
     - One shared helper (e.g., `duration_secs_drag` with `min_decimals(1).max_decimals(2)`: `speed(0.05)` for short animation/transition/motion-path durations, `speed(0.1)` for slide/layer/timeline/timer durations) produces crisp `5.0 s` / `0.5 s` single-decimal display for all tenths while faithfully preserving `0.25 s` / `0.75 s`!
  2. **Scope of `ms` sites:** In addition to the 4 base-plan sites (`properties/slide.rs:626,949,1148` and `layers.rs:1172`), codebase inspection found 4 other `ms` duration/time fields:
     - `properties/inputs.rs:520-532` (Timer duration)
     - `properties/mod.rs:6202-6235` (Object Timing Start/End)
     - `properties/mod.rs:5765-5770` (Video cue `at_ms`)
     - `triggers.rs:2850,3456-3495,3635-3644` (`TimelineReaches` / `CueReached` time)
     - **Recommendation:** Unify **all 4 base-plan sites + Timer duration + `anim_panel.rs` + `ribbon/gallery.rs` (`speed(0.05)`) + `timeline.rs`** onto the shared seconds helper in **S12** so every duration control in the editor uses seconds. Keep timestamp/timecode fields (`Object Timing Start/End`, `Video cue at_ms`, `Trigger TimelineReaches`) either converted in the same pass or explicitly left as follow-up if existing UI tests heavily assert `"Start (ms)"`/`"Time (ms)"` (S12 notes exact impact for both; converting all of them achieves complete UI consistency).

---

## 3. Item-by-Item Verification Audit (Items 1–49)

| # | Source ID | Summary | Verified Status (2026-12-02) | Verified Code Evidence | Assigned Step |
|---|---|---|---|---|---|
| 1 | 0.4.2 R2 | Save prunes unreferenced media | **STILL OPEN** (`HeadlessHost`); **ALREADY FIXED** (desktop `Editor::used_media`) | `crates/control/src/host.rs:276-321` starts from `snapshot_in_memory()`; desktop uses `crates/ui-egui/src/lib.rs:1423-1433` | **S2** |
| 2 | 0.4.2 R8 | `verify_project_with_limits` checks media refs | **STILL OPEN** | `crates/format/src/lib.rs:285-352` discards parsed `Course` at `:335`, never checks refs against `seen_entries` | **S2** |
| 3 | 0.4.2 R3 | Trim state `src` in render & publish | **STILL OPEN** | `crates/render/src/compose.rs:1643-1645`, `crates/publish/src/lib.rs:396-406`, `crates/course/src/media.rs:369`, `crates/course/src/lib.rs:168`, `crates/publish/src/transcode.rs:287`, `apps/coursecraft-cli/src/lib.rs:1398`, `crates/ui-egui/src/lib.rs:1444,4596` | **S2** |
| 4 | 0.4.2 L7 | Control-protocol save path confinement | **STILL OPEN** | `crates/control/src/dispatch.rs:477-484` (`render.slide` raw `fs::write`) and `:260-279` (`file.save` -> `host.rs:472` / `control_adapter.rs:134`) | **S2** |
| 5 | UX-06 | Audio read error dropped -> error history | **PARTLY FIXED** (`pick_audio` STILL OPEN; `pick_lottie`/`pick_fonts`/`dropped_files` ALREADY FIXED) | Open: `apps/coursecraft/src/desktop_app.rs:296-311` (`if let Ok(bytes) = std::fs::read`). Fixed: `:1122-1127`, `:1637-1642`, `:1710-1716` | **S2** |
| 6 | 0.4.4 S7 / N2 | Replace All emptying glossary term skips/reports | **STILL OPEN** | `crates/engine/src/commands/course.rs:739-767`, `crates/course/src/validate/mod.rs:1213-1215`, `crates/engine/src/tests.rs:11208-11219` | **S3** |
| 7 | 0.4.2 N3 | Whitespace-only XLIFF target + unit id in errors | **STILL OPEN** | `crates/format/src/xliff.rs:97-99,1345,1651`; `crates/engine/src/commands/course.rs:674-699`; `apps/coursecraft-cli/src/lib.rs:2024-2033` | **S3** |
| 8 | 0.4.2 N4–N9 | Slide resize (scroll limit, clamps, rounding drift, marker body 14 px, dialog `ResizeMap` & layers, locked ratio) | **STILL OPEN** (all 6 sub-items) | `crates/engine/src/slide_size.rs:53-59,71,84,93,117-120,137-143,148-151,229-232,328-333,349-358`; `crates/course/src/model/objects.rs:1215,1221`; `crates/render/src/compose.rs:2200-2204`; `crates/ui-egui/src/slide_size_dialog.rs:219-264,464-487,594-604` | **S4** |
| 9 | 0.4.0 3.10 | State commands explicit validation (`delete`/`add_extra`/`update`) | **STILL OPEN** | `crates/engine/src/commands/object_states.rs:135-158,368-386,556-623` (rely on `keep_valid`, skipped on `!was_valid` or warning-only master checks) | **S5** |
| 10 | 0.4.0 3.12a | Button label uses state text `runs` (and `text_style`) | **STILL OPEN** | `crates/render/src/compose.rs:1955-2015,3960`, `paint/mod.rs:1182-1356`, `access.rs:2826` | **S5** |
| 11 | 0.4.2 L8 | `position_in_expanded` counts preview subset | **STILL OPEN** | `crates/logic/src/draw.rs:76-105`, `crates/logic/src/lib.rs:1767-1769`, `run/navigation.rs:16,39,52,314` | **S5** |
| 12a | Neon N118(c) | `prevent_base_clicks` blocks base question choices | **STILL OPEN** | `crates/logic/src/run/questions.rs:11-255`, `run/intersections_drag.rs:86-244`, `run/mod.rs:2522-2527`, `crates/render/src/focus.rs:572,638`, `view.rs:841,1509` | **S6** |
| 12b | Neon N3 | Lightbox entry gets Safe Resume outcome layer | **STILL OPEN** | `crates/logic/src/run/navigation.rs:396-452` vs `:248-282`; `docs/spec/triggers.md:320,671` | **S6** |
| 12c | Neon N36(c) | Partly clipped overlay clipped, not hidden | **STILL OPEN** | `crates/render/src/compose.rs:1283-1308`, `media_driver.rs:589`, `crates/playback/src/lib.rs:1042,2558-2598`, `apps/coursecraft-player/src/web_object.rs:132,176-190` | **`[LARGE]` Recommend Defer (Opt. S17)** |
| 13 | 0.4.0 3.6 | Web player saves on `visibilitychange` (hidden) | **STILL OPEN** | `apps/coursecraft-player/src/web_resume.rs:234-248` (only listens to `pagehide`) | **S7** |
| 14 | 0.4.0 3.7a | `with_lms_status` not overwritten in `start` | **STILL OPEN** | `crates/lms/src/bridge.rs:450-453,504-507,550-554` | **S7** |
| 15 | 0.4.0 3.5/3.7d/3.7e | LTI Origin default-port norm, AGS cache key, clear state cookie | **STILL OPEN** (all 3) | `apps/coursecraft-lti/src/server.rs:70,343-348,645-686,724-736,828-882`; `http.rs:254-262` | **S7** |
| 16 | 0.4.0 3.7f | Test: resume from lightbox returns to base slide | **STILL OPEN** (code present, test missing) | Code at `crates/logic/src/suspend/v2.rs:281-282`, `suspend.rs:426-428`; no test in `v2_tests.rs` | **S6** |
| 17 | 0.4.2 L5 | Warn on decorative object with triggers | **PARTLY FIXED** (`audit.rs` flags pointer triggers; `validate/` silent; `audit.rs` misses `KeyPressed`/links/`Video`) | `crates/course/src/audit.rs:392-406,1313-1351`; `crates/course/src/validate/` has 0 checks on `decorative` | **S8** |
| 18 | Neon N114 | `RadioGroup` exposes child radio elements in web player a11y | **STILL OPEN** | `apps/coursecraft-player/src/a11y.rs:685,760-764,875-880,1086-1087`; `crates/render/src/access.rs:213-218,1503,1827-1837` | **S8** |
| 19 | Neon N117(b) | Link focus ring follows rotation and flips | **STILL OPEN** | `crates/render/src/compose.rs:93-122` (`link_group_rect`), `crates/render/src/focus.rs:2466-2501,2679-2684`, `access.rs:1921,2924` | **S8** |
| 20 | Neon N117(e) | Links on text with no trigger follow focus order | **STILL OPEN** | `crates/render/src/access.rs:617-645,863-871,895-908` vs `crates/render/src/focus.rs:481-576` | **S8** |
| 21 | Neon N109 | Properties, `record_narration`, `states` strings through `tl!` | **STILL OPEN** | `crates/ui-egui/src/properties/media.rs` (0 `tl!`), `inputs.rs` (1 double-wrapped `tl!`), `mod.rs` (~50 raw strings), `record_narration.rs` (0 `tl!`), `states.rs:1469` & ~40 raw strings | **S9** |
| 22 | 0.4.0 4.4 | Settings tabs, Open recent, old toolbar Publish & "Paint" | **PARTLY FIXED / STILL OPEN** | `menu.rs:2071-2077` (no tab set), `menu.rs:701-724` (stale web tooltip), `toolbar.rs:519-535` (hides Publish when `!file_ops_available`), `toolbar.rs:588` (`"Paint"`) | **S10** |
| 23 | 0.4.2 R6 | Web-safe New course shortcut + menu entry | **STILL OPEN** | `crates/ui-egui/src/shortcuts.rs:60,878-882` (only `Ctrl+N`), `apps/coursecraft/src/wasm_app.rs:35-49` | **S10** |
| 24 | 0.4.0 4.6 | Web save one-time notice + IndexedDB autosave | **STILL OPEN** | `apps/coursecraft/src/wasm_app.rs:359-385`, `web_state.rs`, `apps/coursecraft/Cargo.toml:53` (no `Storage`/`Idb*` features) | **24a → S10**; **24b → S13 `[LARGE]`** |
| 25 | UX-08 | Web theme sync at start + disable CSV/Quit/Connect agent on web | **STILL OPEN** | `apps/coursecraft/src/wasm_app.rs:120-163`, `main.rs:1329`; `crates/ui-egui/src/lib.rs:769`, `menu.rs:823,906,1116`, `ribbon/mod.rs:401,434` | **S10** |
| 26 | M39 A5 | Larger symbol picker set (bundled font constrained) | **STILL OPEN** | `crates/ui-egui/src/insert_text.rs:32-91` (only 4 arrows, 2 shapes, 2 maths); constrained by `m39_i_insert_tests.rs:339-368` | **S10** |
| 27 | 0.5.2 C2 | Escape in inline text edit keeps text (owner decision) | **STILL OPEN** | `crates/ui-egui/src/canvas/inline_edit.rs:2387-2391` (`cancel_inline_edit` on `escaped`) | **S10** |
| 28 | 0.4.2 doc | Remove `_pending driver run_` from `m31-report.md` | **STILL OPEN** | `docs/testing/m31-report.md:32-37` (stale duplicate above `:39-43`) | **S1** |
| 29 | 0.8.2 R1 | `text_secondary` on `pressed`/`hover_raised` & `danger` on `pressed` ≥4.5:1 + tests | **STILL OPEN** | `crates/render/src/design.rs:288-344,872-924` (dark `text_secondary` on `pressed` 3.72, `hover_raised` 4.02; light `pressed` 3.95; `danger` on `pressed` 3.15/3.31) | **S1** |
| 30 | 0.8.2 R3/UX-17 | `quiet_primary_button`/`destructive_action_button`, `.fill(TRANSPARENT)`, plain Delete buttons | **PARTLY FIXED** (`primary_button`/`quiet_button_enabled` fixed; `inline_edit.rs` **NOT APPLICABLE**; rest STILL OPEN) | `lib.rs:700-719`; `question.rs:1230,1322,1456,1872,2298`; `variables.rs:327`; `overlays.rs:141,163,179,223`; Delete buttons at `layers.rs:896`, `media_library.rs:216,495`, `menu.rs:1932`, `slides.rs:1004,1638,2577,2783`, `states.rs:1044`, `text_styles_ui.rs:243,345`, `version_history.rs:123,165` | **S11** |
| 31 | 0.8.2 R6 | Hover `Grab` on slide/map/layer rows; `table_border_hit` hover cursor | **PARTLY FIXED** (active drag `Grabbing`/`Resize*` ALREADY FIXED; hover STILL OPEN) | Hover open: `slides.rs:2172-2177`, `course_map.rs:382`, `layers.rs:559`, `canvas/overlays.rs:574-988` (missing `table_border_hit` from `hit_test.rs:559`) | **S11** |
| 32 | 0.8.2 §2 | Hover fill on scene/bank headers, media library rows, map thumbnails | **STILL OPEN** | `slides.rs:1884-1968,2412-2494`; `course_map.rs:211-255,417-442`; `media_library.rs:311-379,653-700` | **S11** |
| 33 | 0.8.2 §2 | Light-mode dock tabs elevation | **STILL OPEN** | `crates/ui-egui/src/dock.rs:434-456` (`style(ui)` never overrides light tab colors) | **S11** |
| 34 | UX-04 | Inspector overflow: media URL error, trim & timer rows | **STILL OPEN** | `properties/mod.rs:5586-5594,5662-5670,5826-5834,5936-5945`; `properties/media.rs:504-524`; `properties/inputs.rs:594-661` | **S12** |
| 35 | UX-10 | Wrong disabled reasons in Outline & Icon dialog | **STILL OPEN** | `crates/ui-egui/src/outline.rs:185-217`; `crates/ui-egui/src/icon_ui.rs:97-105,187-189,304-310` | **S11** |
| 36 | UX-12 | Empty states: filtered vars, spell, log, map, media library | **PARTLY FIXED** (Course vars fixed; 5 others STILL OPEN) | Open: `variables.rs:629-674` (Built-in), `spell_check.rs:828-833`, `preview.rs:1642-1665`, `course_map.rs:141-207`, `media_library.rs:322-328` (filtered) | **S11** |
| 37 | UX-14 | Unify duration units to seconds (storage stays ms) | **STILL OPEN** | `properties/slide.rs:618-640,941-955,1137-1163`; `layers.rs:1167-1175` (plus `inputs.rs:520`, `mod.rs:5765,6202`, `triggers.rs:3487`, `anim_panel.rs:376,604`, `ribbon/gallery.rs:796`, `timeline.rs:755`) | **S12** |
| 38 | 0.8.2 §2 | Selected state on Flip H/V, spell suggestion, zoom presets, table margins | **STILL OPEN** (all 4) | `properties/mod.rs:4355-4380,6329-6372`; `size_panel.rs:401-431`; `spell_check.rs:829-833`; `canvas/mod.rs:1195-1202`; `ribbon/contextual.rs:813-825` | **S11** |
| 39 | UX-17/18 | Singular slide paste, `"Colour"` spelling, Phosphor icons vs Unicode glyphs, dialog Close footers | **STILL OPEN** (`anim_panel.rs:629` is FALSE POSITIVE; real Unicode buttons elsewhere + bonus `slide.rs:548`) | `clipboard.rs:1010-1017`, `properties/slide.rs:548-550`; ~18 US `"Color"` sites across `ui-egui`; `grid_panel.rs:97`, `properties/shape_text.rs:872,892,912,3194,3202,3211`, `properties/inputs.rs:1023,1032,1040`; `media_library.rs:111-121`, `preferences.rs:112-251`, `version_history.rs:75-133` | **S9** |
| 40 | Neon-only (13) | States Initial pill, dock pill artifact, validation chip open state, triggers `Own`, File nav, export dismiss, updates checking, var rename error, eyedropper loop/r-click, toolbar carets in Master View, Table Inspector no-cell, media delete count, floating panel min width | **STILL OPEN** (all 13) | `states.rs:828,949`; `timeline.rs:585-599`; `status.rs:523-535`; `triggers.rs:2260-2278`; `file_page.rs:222-228`; `export_dialog.rs:274-280`; `updates.rs:490-494`; `variables.rs:465-474`; `eyedropper.rs:145-171`; `toolbar.rs:463,514` & `widgets.rs:452`; `table_chart.rs:60-154`; `media_library.rs:518-521,767`; `panels.rs:245-253` | **S12** |
| 41 | Cleanup | `DESIGN.md` teal palette & "blue" wording; remove unused `IconTone::Accent` | **STILL OPEN** | `DESIGN.md:17-49,179-210`; `crates/ui-egui/src/widgets.rs:15-23,287` (0 callers) | **S1** |
| 42 | 0.5.2 P1 / P9 | Ctrl+S save off UI thread; autosave clone off UI thread | **STILL OPEN** (P1 open; P9 zip/verify already threaded, clone & owner marker on UI thread) | `apps/coursecraft/src/desktop_app.rs:598-685,1049-1113`; `apps/coursecraft/src/main.rs:682-690,832,883`; `files.rs:131-168,208-229` | **S15 `[LARGE]`** |
| 43 | 0.5.2 P2 | Picture decode off UI thread with placeholder | **STILL OPEN** | `crates/render/src/media.rs:408-430,1446-1573` (`:1490` sync `decode_image_fitted`) | **S16 `[LARGE]`** |
| 44 | 0.5.2 P4 | Ribbon `refresh_text_state` cached on selection/text change | **STILL OPEN** | `crates/ui-egui/src/ribbon/mod.rs:127-141,793`; `text_format.rs:532` (double `targets()` call) | **S14** |
| 45 | 0.5.2 P10 | Web player builds a11y tree only when changed | **STILL OPEN** | `apps/coursecraft-player/src/a11y.rs:284-346` (`:305`); `apps/coursecraft-player/src/app.rs:1123-1178,1334` | **S14** |
| 46 | 0.4.0 5.13 | Serialise player effects only when logging is on | **STILL OPEN** | `apps/coursecraft-player/src/app.rs:499-514` (`:502` unconditional `serde_json::to_string`) | **S14** |
| 47 | 0.4.0 5.5 | `fill_item_links` skips text items with no link | **STILL OPEN** | `crates/render/src/text_layout.rs:2017-2155` | **S14** |
| 48 | 0.4.0 5.14 | Compose avoids redundant hover/down state scans | **STILL OPEN** | `crates/render/src/compose.rs:1883-1910` (3 extra scans after `resolve_state_overrides`) | **S14** |
| 49 | 0.4.0 residuals | `layout_videos` no clone, cache `play_plan()`, checkerboard fewer rects | **STILL OPEN** | `crates/ui-egui/src/preview.rs:1011,1017-1024`; `crates/ui-egui/src/states.rs:537-563` | **S14** |

---

## 4. Global Implementation Rules (Apply to Every Step)

1. **No crashes:** Zero `unwrap`, `expect`, `panic!`, `unreachable!`, `todo!` in non-test code; `unsafe_code = "forbid"`. Treat all input-derived numbers as hostile.
2. **Workspace Clippy lints (`Cargo.toml:110-115`):** `cognitive_complexity = "deny"`, `too_many_arguments = "deny"`, `wildcard_imports = "deny"`. Extract small helpers and parameter structs rather than adding `#[allow(...)]`.
3. **Layering & Wasm (`xtask/src/main.rs:44-80,151-172`):** Respect crate layers (L0–L6) and keep all 20 `WASM_CRATES` building under `cargo xtask wasm`. Desktop threads belong behind `#[cfg(not(target_arch = "wasm32"))]`.
4. **No new crate dependencies** unless already present in `Cargo.lock` (additional features on `web-sys` are allowed since `web-sys 0.3.107` is already locked).
5. **Specs, UI docs & `CHANGELOG.md`:**
   - Runtime changes update `docs/spec/triggers.md` in the same commit.
   - `course.json` changes update `docs/spec/course-model.md` in the same commit.
   - UI changes update `docs/ui/` (`ribbon.md`, `contextual-tabs.md`, `shell-panels-dialogs.md`, `localization.md`, and `feature-parity.md` with recounted summary totals whenever a status mark changes) in the same commit.
   - Add plain-words bullet(s) under a new `## Unreleased` section at the top of `CHANGELOG.md` (above `## 0.8.5`) for user-visible steps.
6. **Gate & commits:** Run `cargo xtask ci` (knowing Windows CRLF checkouts fail only on `story_catalog`/`story_model` line endings) after each step; one commit per step on `m69-open-items`. Do not push or touch `main`.

---

## 5. Detailed Implementation Steps (`S1`–`S16`, plus Optional `S17`)

---

### S1 — Palette Contrast, `DESIGN.md` Sync, Dead `IconTone::Accent` Removal, and `m31-report.md` Cleanup

- **Scope:** Items **28**, **29**, **41**
- **Files and functions:**
  - `crates/render/src/design.rs`: `Palette::dark` (`:288-314`), `Palette::light` (`:318-344`), `button_rest_fill` / `button_rest_fill_raised` (`:588-604`), tests `dark_palette_matches_spec_hex_values` (`:816-841`), `light_palette_matches_spec_hex_values` (`:844-869`), `wcag_contrast_requirements_dark_and_light` (`:872-924`), `interaction_states_are_visible_and_monotonic` (`:927-965`).
  - `crates/ui-egui/src/widgets.rs`: `enum IconTone` (`:15-23`), `icon_button_impl` (`:246-310`, specifically `:287`).
  - `DESIGN.md`: dark/light YAML tokens (`:1-60`), prose references (`:179-210`).
  - `docs/testing/m31-report.md`: lines `:32-37`.
- **Exact change:**
  1. **Palette contrast (`crates/render/src/design.rs`):** Adjust `hover`/`hover_raised`/`pressed`, `text_secondary`, and `danger` so **every** required pair achieves WCAG AA (`≥ 4.5:1`) while keeping `interaction_states_are_visible_and_monotonic` (`hover/panel ≥ 1.25`, `hover_raised/raised ≥ 1.30`, `pressed/hover ≥ 1.15`, `rest/surface ≥ 1.10`, and `rest < hover < pressed` on both `panel` and `raised`) strictly passing:
     - **Dark:** tighten `hover` to `#3A3A40` (vs `panel` `#252528`: `1.36:1`), `hover_raised` to `#42424A` (vs `raised` `#2F2F33`: `1.35:1`), `pressed` to `#46464E` (vs `hover`: `1.21:1`, `> hover_raised`); lighten `text_secondary` from `#A8A8B0` to `#B4B4BC` (vs `pressed`: `4.54:1`, vs `hover_raised`: `4.83:1`); lighten `danger` from `#FF6B63` to `#FF9892` (vs `pressed`: `4.52:1`, vs `hover_raised`: `4.81:1`, vs `panel`: `7.41:1`). Keep `button_rest_fill = #313136` (`1.18:1` on `panel`) and `button_rest_fill_raised = #38383E` (`1.15:1` on `raised`).
     - **Light:** keep `hover = #DCDCE3`, `hover_raised = #DCDCE3`, `pressed = #CACAD4`; darken `text_secondary` from `#5E5E66` to `#52525A` (vs `pressed`: `4.76:1`, vs `hover`: `5.57:1`) and `danger` from `#D70015` to `#AD0012` (vs `pressed`: `4.64:1`, vs `hover`: `5.44:1`, vs `panel`: `6.94:1`).
     - Verify exact ratios via `contrast_ratio()` in unit tests; if `text_tertiary` on `panel` or any other check needs nudging, keep `text_tertiary` strictly dimmer than `text_secondary` and `>= 4.5:1` on `panel`.
  2. **Remove dead `IconTone::Accent` (`crates/ui-egui/src/widgets.rs`):** Delete the unused `Accent` variant from `IconTone` (`:19`) and its match arm in `icon_button_impl` (`:287`).
  3. **Sync `DESIGN.md`:** Replace all stale Signal Blue accent hexes (`#0A6CFF`/`#0066E0`/etc.) and stale `text-tertiary`, `danger`, `warning`, `adjust-handle`, `hover`, `hover-raised`, `pressed`, `text-secondary` tokens with the exact final values in `crates/render/src/design.rs`; rewrite `"blue"` / `"Signal Blue"` / `"Link Blue"` prose at `:179-210` to describe the teal palette accurately.
  4. **Clean `docs/testing/m31-report.md`:** Remove the stale duplicate `## Release Gate & Performance (Driver)` `_pending driver run_` block at lines `:32-37` (actual passing results remain immediately below at `:39-43`).
- **Tests to add (and existing tests to update):**
  - Update `dark_palette_matches_spec_hex_values` (`design.rs:816-841`) and `light_palette_matches_spec_hex_values` (`design.rs:844-869`) — *reason: intentional palette token update for WCAG AA on pressed/hover_raised*.
  - Extend `wcag_contrast_requirements_dark_and_light` (`design.rs:872-924`) to assert `>= 4.5` for: `text_secondary` on `hover_raised`, `text_secondary` on `pressed`, and `danger` on `panel`, `raised`, `hover`, `hover_raised`, and `pressed` in both themes.
- **Docs to update:** `DESIGN.md`, `docs/testing/m31-report.md`, `CHANGELOG.md` (create `## Unreleased`).
- **Risk:** **Low.** Pure token, doc, and dead-enum cleanup. Wasm-safe (L3/L6).

---

### S2 — Save Media Pruning, Project Verify Media Check, State `src` Trimming, Control Save Confinement, and Audio Read Error

- **Scope:** Items **1**, **2**, **3**, **4**, **5** (Group A)
- **Files and functions:**
  - `crates/course/src/media.rs`: `visit_object_with_owner` (`:361-405`), add shared helper `referenced_media_keys(course: &Course) -> (BTreeSet<String>, Vec<String>)` (single files + web-folder prefixes `web/<name>/`).
  - `crates/course/src/lib.rs`: `media_references` (`:163-236`), re-export `referenced_media_keys`.
  - `crates/render/src/compose.rs`: `resolve_state_overrides` (`:1643-1645`).
  - `crates/publish/src/lib.rs`: `build_package_entries` (`:396-406`); `crates/publish/src/transcode.rs`: `estimate_package` (`:287`).
  - `apps/coursecraft-cli/src/lib.rs`: `build_manifest_xml` (`:1398`).
  - `crates/ui-egui/src/lib.rs`: `slide_media` (`:1444`), `used_media` (`:1423-1433`), `referenced_media_srcs` / `web_folder_prefixes` (`:4588-4619`).
  - `crates/control/src/host.rs`: `ControlHost` trait (`:64-159`), `HeadlessHost` (`:232-241`), `collect_media_for_save` (`:276-321`), `HeadlessHost::save` (`:472-548`).
  - `crates/control/src/dispatch.rs`: `file.save` (`:260-279`), `render.slide` (`:436-506`, specifically `:477-484`).
  - `apps/coursecraft/src/control_adapter.rs`: `EditorHostAdapter` (`:55-61`, `:134-243`).
  - `crates/format/src/lib.rs`: `verify_project` (`:277-279`), `verify_project_with_limits` (`:285-352`); `crates/format/src/io.rs`: `save_ccraft_atomic` (`:149`); `apps/coursecraft/src/files.rs`: `verify_ccraft_file` (`:164-168`).
  - `apps/coursecraft/src/desktop_app.rs`: `pick_audio` (`:296-311`), `set_error` (`:707-711`), plus `pick_player_image` (`:333-336`) and `pick_resource_file` (`:364-367`).
- **Exact change:**
  1. **Item 3 (State `src` trimming — fix first at the canonical source):**
     - In `crates/render/src/compose.rs:1643-1645`, change `state.src.as_deref().filter(|s| !s.is_empty())` to `state.src.as_deref().map(str::trim).filter(|s| !s.is_empty())`.
     - In `crates/course/src/media.rs:369-376`, trim `state.src` (`let trimmed = src.trim();`) before emitting `MediaRef { src: trimmed, role: MediaRole::StateImage, .. }` (still emits `""` when whitespace-only, matching `StateImage`'s empty-skip contract without hiding `validate/objects.rs:1638`'s warning, which reads `s.src` directly).
     - In `crates/publish/src/lib.rs:396`, `crates/publish/src/transcode.rs:287`, `crates/course/src/lib.rs:168`, `apps/coursecraft-cli/src/lib.rs:1398`, and `crates/ui-egui/src/lib.rs:1444,4596`, guard optional/state slots with `r.src.trim().is_empty()` and use `r.src.trim()`.
  2. **Item 1 (Prune unreferenced media on `HeadlessHost::save`):**
     - Add `coursecraft_course::referenced_media_keys(course)` wrapping `visit_course_media(course, MediaScope::AllIncludingTemplates, ...)` (returns `(exact_files: BTreeSet<String>, web_prefixes: Vec<String>)` covering every object, master, template, bank, state, state-extra, resource, font, background audio, player logo, player cover, and web folder). Reuse it in `crates/ui-egui/src/lib.rs` (`used_media`) so desktop and headless never drift.
     - Rewrite `HeadlessHost::collect_media_for_save` (`crates/control/src/host.rs:276-321`) so it starts from `referenced_media_keys(&self.session.course)` instead of dumping `snapshot_in_memory()`:
       - Look up each referenced file in `in_memory` first, falling back to `media_dir` on disk.
       - For each referenced `WebFolder` prefix `web/<name>/`, include **both** matching in-memory entries (`key.starts_with(prefix)`) — crucial when a `.ccraft` archive has no `media_dir` on disk! — and disk folder files when `media_dir` exists.
     - **Undo safety:** In `HeadlessHost::save` (`:495, 520, 540`), do **not** overwrite `self.media_source` with the pruned list via `set_in_memory(&media)` (which would break `edit.undo` after deleting an object and saving). Instead, merge newly disk-loaded referenced entries into `media_source` while keeping existing in-memory entries (matching `Editor::used_media()`).
  3. **Item 2 (`verify_project_with_limits` checks media references):**
     - Keep `verify_project` non-blocking on missing media because it gates **every** `.ccraft` save and autosave (including in-progress courses opened from bare `course.json` before all media are imported).
     - Introduce `#[derive(Debug, Clone, Default, PartialEq, Eq)] pub struct VerifyReport { pub missing_media: Vec<String> }` in `crates/format/src/lib.rs`.
     - Change `verify_project` / `verify_project_with_limits` to return `Result<VerifyReport, FormatError>` (or keep `verify_project_with_limits` returning `Result<VerifyReport, FormatError>` and update the 2 non-test callers: `crates/format/src/io.rs:149` and `apps/coursecraft/src/files.rs:166`).
     - At `crates/format/src/lib.rs:335`, retain the parsed `course = Course::from_json(text)?;`. After the ZIP scan loop finishes, walk `visit_course_media(&course, MediaScope::AllIncludingTemplates, ...)`: skip `http://`/`https://` URLs and empty optional slots (`VideoPoster`, `PictureFill`, `StateImage`, `StateExtraImage`), verify `seen_entries.contains(&format!("media/{src}"))` for files and `seen_entries.contains(&format!("media/{path}/{entry}"))` (or prefix `media/{path}/`) for `WebFolder`, and push deduplicated missing paths in deterministic order to `report.missing_media`. Callers (`io.rs:149`, `files.rs:166`) log a warning (`log::warn!`) when `!report.missing_media.is_empty()` without failing the save.
  4. **Item 4 (Control-protocol save path confinement):**
     - Add `fn allowed_write_roots(&self) -> Vec<PathBuf>` on `ControlHost` (`crates/control/src/host.rs`) with default implementation returning the canonical parent directory of `self.info().path` (when `Some`) plus `std::env::temp_dir()`. Add `pub fn with_allowed_roots(...)` on `HeadlessHost` (and implement on `EditorHostAdapter` using `project.path` parent + `temp_dir`).
     - Add a pure helper `check_write_path(target: &Path, allowed_roots: &[PathBuf]) -> Result<PathBuf, String>` in `crates/control/src/dispatch.rs`: reject empty paths, reject `Component::ParentDir` (`..`) or null bytes, walk up to the nearest existing ancestor, canonicalize that ancestor (resolving symlinks!), re-attach the remaining normal components, and verify `resolved.starts_with(&canonical_root)` for at least one root in `allowed_roots`.
     - Enforce `check_write_path` in **both** `render.slide` (`dispatch.rs:477`, returning `ERR_INVALID_PARAMS` / `ERR_FORBIDDEN` before `fs::write`) AND `file.save` (`dispatch.rs:260`, when `"path"` is provided).
  5. **Item 5 (Audio read error -> error history):**
     - In `apps/coursecraft/src/desktop_app.rs:296-311` (`pick_audio`), replace `if let Ok(bytes) = std::fs::read(&path)` with `match std::fs::read(&path) { Ok(bytes) => ..., Err(e) => self.set_error(format!("Failed to read {name}: {e}")), }` (matching `pick_lottie:1122`, `pick_fonts:1637`, `handle_dropped_files:1710`). Also upgrade `pick_player_image` (`:333-336`) and `pick_resource_file` (`:364-367`) to include `{e}` via `self.set_error(...)` so no file-read error is silently dropped from error history.
- **Tests to add (and existing tests to update):**
  - **Update** `crates/control/src/tests.rs:570-603` (`headless_save_ccraft_preserves_opened_media`) and `:947-968` (`m55a_m02_headless_json_save_io_error_has_no_zip_prefix`): reference `"logo.png"` / `"pic.png"` in the course so they test referenced media (reason: unreferenced media is now intentionally pruned).
  - **Update** `crates/format/src/tests.rs:727` (`verify_project_accepts_valid_archive_and_rejects_corrupt_ones`): expect `Ok(VerifyReport::default())` instead of `Ok(())` (reason: `verify_project` now returns `VerifyReport`).
  - **Add:**
    - `crates/control/src/tests.rs`: save prunes unreferenced media while preserving objects/masters/banks/states/resources/fonts/in-memory web folders, AND `edit.undo` after save still restores deleted object's media.
    - `crates/control/src/tests.rs`: `render.slide` and `file.save` reject paths outside allowed roots (including `..` traversal and symlink escape).
    - `crates/format/src/tests.rs`: `verify_project_with_limits` reports missing media in `VerifyReport.missing_media` and empty list when all refs resolve.
    - `crates/render/src/m29_state_resolver_tests.rs` & `crates/publish/src/tests.rs`: whitespace-only `state.src = Some("   ")` falls back to base image in compose and does not fail publish with `MissingMedia`.
    - `apps/coursecraft/src/tests.rs`: `pick_audio` (both `background = false` and `true`) with nonexistent `test_picked_audio` records error in `editor.ui.last_error` and `editor.ui.error_history`.
- **Docs to update:** `CHANGELOG.md` (`## Unreleased`).
- **Risk:** **Low–Medium.** Watch Windows canonicalization (`\\?\` prefix consistency when comparing `resolved.starts_with(&canonical_root)` — always canonicalize both `root` and existing ancestor through `std::fs::canonicalize`). Wasm-safe (`control` and `desktop_app` are desktop-only; `course`, `format`, `render`, `publish` stay pure Rust).

---

### S3 — Glossary Replace All & XLIFF Whitespace Targets / Unit-ID Errors

- **Scope:** Items **6**, **7** (Group B)
- **Files and functions:**
  - `crates/engine/src/commands/course.rs`: `course_replace` (`:715-768`), `course_import_xliff` (`:674-699`).
  - `crates/format/src/xliff.rs`: `ParsedText::is_empty` (`:97-99`), `fill_xliff` (`:276`), `apply_unit` (`:1341-1354`), `set_text` (`:1651`), plus new `pub fn unit_id_for_issue_path(course: &Course, issue_path: &str) -> Option<String>`.
  - `apps/coursecraft-cli/src/lib.rs`: `run_import_xliff` (`:2024-2033`).
  - `crates/ui-egui/src/find.rs`: `run_replace` (`:386-401`).
- **Exact change:**
  1. **Item 6 (`course.replace` skipping required-non-empty fields):**
     - In `crates/engine/src/commands/course.rs:715-768`, add helper `is_required_non_empty(loc: &Location) -> bool` returning `true` for locations that `validate()` rejects if blank/empty: `course/title`, `glossary/{id}/term`, `resource/{id}/title`, `question/accepted/{index}`, and `question/pair/{id}/left|right` (at minimum `glossary/*/term`, ideally all 5 required text fields).
     - Before mutating a `StringTarget::Plain(s)` where `is_required_non_empty(&loc)` is true, snapshot `let before = s.clone();`. Run `replace_in_target(...)`. If `s.trim().is_empty()`, restore `*s = before;`, do not add to `replaced`, and increment `skipped_empty += 1` (and collect location label in `skipped_locations: Vec<String>` if helpful).
     - Keep applying all other matches normally, then run `keep_valid(s, was_valid)?;`.
     - Return `json!({ "replaced": replaced, "skipped_variable_refs": skipped, "skipped_empty": skipped_empty })` (in both the `replaced == 0` early return at `:764` and the normal return at `:767`).
     - In `crates/ui-egui/src/find.rs:386-401`, read `reply["skipped_empty"].as_u64().unwrap_or(0)` and include a clear localized status notice (via `tl!` / `I18N.trn`) when `skipped_empty > 0` (e.g., explaining that glossary terms / required titles cannot be emptied).
  2. **Item 7 (Whitespace-only XLIFF targets & unit ids in validation errors):**
     - In `crates/format/src/xliff.rs`, add `pub fn is_blank(&self) -> bool { self.segments.iter().all(|s| s.text.trim().is_empty()) }` (or update `ParsedText::is_empty`? Adding `is_blank()` preserves exact semantics for any external caller of `is_empty()` while `apply_unit` at `:1345` checks `if target.is_blank()`). Keep non-blank targets with surrounding whitespace untouched (so `<target>  Port  </target>` still applies verbatim!). Also use `!text.trim().is_empty()` in `fill_xliff` (`:276`).
     - Add `pub fn unit_id_for_issue_path(course: &Course, issue_path: &str) -> Option<String>` in `crates/format/src/xliff.rs` mapping JSON-pointer validation paths (`/title`, `/glossary/{i}`, `/resources/{i}`, `/scenes/{si}/slides/{li}/question/accepted/{ai}`, `/banks/{bi}/slides/{li}/question/accepted/{ai}`, and matching pair left/right) to their exact XLIFF unit id (`course/title`, `glossary/{id}/term`, `resource/{id}/title`, `slide/{id}/question/accepted/{ai}`, etc.).
     - Use `unit_id_for_issue_path` in **both** `crates/engine/src/commands/course.rs:691-696` (`course_import_xliff`) AND `apps/coursecraft-cli/src/lib.rs:2024-2033` (`run_import_xliff`): format as `"translated course is invalid: {} (unit {})"` when resolved, falling back to `"translated course is invalid: {} ({})"` with `issue.path` when no unit corresponds (e.g. `/language`).
- **Tests to add (and existing tests to update):**
  - **Update** `crates/engine/src/tests.rs:11208-11219` (`course_find_and_replace_on_glossary_entries`): assert that replacing `"Acme Token"` with `""` across the course succeeds, leaves the glossary term intact, replaces the term in other locations (glossary definition / slide text), and returns `skipped_empty: 1` (reason: base plan item 6 explicitly changes this contract).
  - **Keep passing (sensitive):** `crates/format/src/tests.rs:1267-1315` (`m67_s2_xliff_exports_and_applies_hotspot_region_label`) — verify `<target>  Port  </target>` is still applied.
  - **Add:**
    - `crates/format/src/xliff/tests.rs`: whitespace-only `<target>   \n\t </target>` on a glossary term (and slide text) is recorded in `report.missing_target` and leaves the existing glossary term untouched; unit tests for `unit_id_for_issue_path`.
    - `crates/engine/src/tests.rs` & `apps/coursecraft-cli`: XLIFF import validation failure names the XLIFF unit id in the error message.
- **Docs to update:** `CHANGELOG.md`.
- **Risk:** **Low.** Pure Rust, L3/L5/L6/CLI, wasm-safe.

---

### S4 — Slide Resize Accuracy, Model Limits, Marker Body Scaling, and Slide Size Dialog

- **Scope:** Item **8** (`N4`, `N5`, `N6`, `N7`, `N8`, `N9` — Group C)
- **Files and functions:**
  - `crates/course/src/model/objects.rs` & `crates/course/src/lib.rs`: export canonical model limit constants (`MAX_TEXT_SIZE = 400.0`, `MAX_OUTLINE_WIDTH = 50.0`, `MAX_PARAGRAPH_SPACING = 200.0`, `MAX_SHADOW_OFFSET = 200.0`, `MAX_SHADOW_BLUR = 100.0`, `MAX_GLOW_SIZE = 100.0`, `MAX_CELL_MARGIN = 500.0`, `DEFAULT_MARKER_DOT_SIZE = 36.0`).
  - `crates/course/src/validate/objects.rs`: reference those shared constants instead of hardcoded literals (`:140,150,356,638,648,769,837-854,1047,1577`).
  - `crates/engine/src/slide_size.rs` & `crates/engine/src/lib.rs`: `ResizeMap`, `ResizeMode`, `MIN_SIDE`, `MAX_W`, `MAX_H`, `scale_text_style`, `scale_runs`, `scale_outline`, `scale_paragraph`, `scale_shadow`, `scale_glow`, `scale_object`, `scale_state_extra`, `scale_slide`, `set_slide_size`.
  - `crates/render/src/compose.rs`: `ObjectKind::Marker` arm (`:2184-2223`, specifically `:2200-2204`); `crates/render/src/paint/controls.rs`: `paint_marker` (`:826-847`).
  - `crates/ui-egui/src/slide_size_dialog.rs`: remove duplicate `ResizeMap` (`:219-264`), update `compute_impact` (`:317-393`), `draw_placement_preview` (`:399-505`), and locked-aspect input handling (`:557-564, 590-605`).
- **Exact change:**
  1. **N4 (Scroll panel content limit vs frame limit):** In `crates/engine/src/slide_size.rs:227-233, 328-333`, when `matches!(o.kind, ObjectKind::ScrollPanel { .. })`, clamp `o.frame.h` to `1.0..=MAX_SCROLL_CONTENT_HEIGHT` (20,000) before setting `frame_h = o.frame.h`, then compute `*content_height = m.len(*content_height).max(frame_h).clamp(0.0, MAX_SCROLL_CONTENT_HEIGHT)`. This guarantees `content_height >= frame.h` always holds without breaking the schema v1 `20_000` contract in `docs/spec/course-model.md:248`.
  2. **N5 (Model limits & complete scaling):** Replace every magic clamp in `slide_size.rs` (`:71, 84, 93, 117-120, 137-143`) with the exported `coursecraft_course::MAX_*` constants. Also scale three currently missed length properties in `slide_size.rs`:
     - `paragraph.line_height` (`LineHeight::Exact(px)` / `LineHeight::AtLeast(px)` clamped to `1.0..=LineHeight::MAX`),
     - `ObjectKind::Icon { outline, background, .. }` (`outline` and `background.outline`),
     - `TableCell` `borders` and `margins` (clamped to `0.0..=MAX_CELL_MARGIN`).
  3. **N6 (Eliminate cumulative rounding drift):**
     - Compute `ResizeMap` internally in `f64` (`factor: f64, dx: f64, dy: f64`) and cast back to `f32` only at the end (`clamp_coord`, `clamp_len`).
     - Remove `.round()` from `scale_object` (`:229-232`), `scale_state_extra` (`:148-151`), `scale_slide` question frame & regions (`:349-358`), and guides (`:413-417`). Replace `round_len` with `clamp_len(v: f32, min: f32, max: f32) -> f32` (snapping values within `1e-4` of an integer back to the exact integer so clean resizes like `1280→1920` stay crisp integers while `1280→960→1280` round-trips with `< 0.01 px` drift even after 10 cycles).
  4. **N7 (Marker body text not fixed at 14 px):**
     - In `crates/render/src/compose.rs:2200-2204`, derive default marker body size from the marker's dot frame relative to its 36 px default:
       `let dot_scale = (rect.width().min(rect.height()) / coursecraft_course::DEFAULT_MARKER_DOT_SIZE).clamp(0.5, 8.0);`
       `let body_size = (14.0 * dot_scale).clamp(1.0, coursecraft_course::MAX_TEXT_SIZE);`
     - In `paint_marker` (`crates/render/src/paint/controls.rs:828-835`), scale `title_run.size` (`16.0 * dot_scale`) and card `max_width` (`360.0 * dot_scale * scale`, clamped to `slide_rect.width()`) consistently from `dot_scale` (at the default 36×36 marker, `dot_scale == 1.0`, preserving exact 14 px body / 16 px title / 360 px card on every existing course with zero schema change!). Explicit `run.size` overrides still win and scale via `scale_runs`.
  5. **N8 (Shared engine `ResizeMap` & layer objects in preview):**
     - Make `ResizeMap`, `ResizeMode`, `MIN_SIDE`, `MAX_W`, `MAX_H` `pub` from `coursecraft_engine::slide_size` (re-exported in `crates/engine/src/lib.rs`), with `ResizeMap::new(old_w, old_h, new_w, new_h, mode)` and `ResizeMap::project_frame(self, frame: Rect) -> Rect` (using the exact same `f64` math as `scale_object`).
     - Delete the duplicate `struct ResizeMap` in `crates/ui-egui/src/slide_size_dialog.rs:219-264` and use `coursecraft_engine::slide_size::ResizeMap`.
     - In `draw_placement_preview` (`slide_size_dialog.rs:464-487`), draw both `slide.objects` AND `slide.layers.iter().flat_map(|l| l.objects.iter())` (matching `compute_impact` at `:368-372`), rendering layer objects slightly softer or after base objects so layers are clearly visible in the preview.
  6. **N9 (Locked ratio recomputes edited side on clamp):**
     - Add a pure helper `apply_locked_dimension(edited_w: bool, w: &mut u32, h: &mut u32, ratio: f64)` in `slide_size_dialog.rs`:
       - When `edited_w`: clamp `*w` into `SLIDE_W_RANGE`; compute `raw_h = f64::from(*w) / ratio`; clamp `*h = raw_h.round().clamp(100.0, 4320.0) as u32`; if `raw_h < 100.0 || raw_h > 4320.0`, recompute `*w = (f64::from(*h) * ratio).round().clamp(100.0, 7680.0) as u32`.
       - Symmetric for `!edited_w`.
     - Call `apply_locked_dimension` in both the Dimensions drag handler (`:594-604`) and the `"Custom"` preset click (`:557-564`).
- **Tests to add (and check existing):**
  - Check existing `course.set_slide_size` tests in `crates/engine/src/tests.rs` for any assertion expecting integer rounding on fractional scales (update only if any depended on `.round()`, with reason).
  - Add in `crates/engine/`:
    - Upscaling a tall `ScrollPanel` (`h = 15000`) by 2× produces a valid course (`frame.h <= 20_000`, `content_height >= frame.h`).
    - Repeated resizes (`1280×720 → 960×720 → 1280×720` × 10) keep object frames within `< 0.1 px` of original.
    - `line_height`, `Icon` outlines, and `TableCell` borders/margins scale and stay within `coursecraft_course::MAX_*` bounds.
  - Add in `crates/render/`: marker body resolved run size scales with marker dot frame (14 px at 36×36, 28 px at 72×72).
  - Add in `crates/ui-egui/`: `apply_locked_dimension` preserves aspect ratio when dependent side clamps (e.g., 1:1 square dragging W to 6000 → `4320×4320`, 4:1 wide dragging W to 200 → `400×100`), and `draw_placement_preview` renders layer objects.
- **Docs to update:** `docs/ui/shell-panels-dialogs.md:134` (remove stale `⛔` note on Slide Size dialog since Lock aspect ratio, default size, and scale content are all built), `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Watch `f32`/`f64` non-finite guards everywhere. Wasm-safe (L1/L3/L5/L6).

---

### S5 — State Command Validation, Button State Text Runs, and Partial-Preview Bank Draw Indexing

- **Scope:** Items **9**, **10**, **11** (Group D part 1)
- **Files and functions:**
  - `crates/engine/src/commands/object_states.rs`: `object_update_state` (`:135-158`), `object_delete_state` (`:368-386`), `object_state_add_extra` (`:556-623`), plus helper `validate_state_def` / `validate_state_extra`.
  - `crates/render/src/compose.rs`: `Visual::Button` (`:328-337`), `compose_object_opts` `ObjectKind::Button` arm (`:1955-2015`), `fill_item_variables` (`:3960`).
  - `crates/render/src/paint/mod.rs`: `Visual::Button` painting (`:1182-1356`).
  - `crates/render/src/access.rs`: `item_text` (`:2826`).
  - `crates/logic/src/draw.rs`: `play_order_with_origin` (`:43-73`), `position_in_expanded` (`:76-105`), `expanded_start` (`:109-114`).
  - `crates/logic/src/lib.rs`: `Player::slide_position` (`:1767-1769`).
- **Exact change:**
  1. **Item 9 (`object_states.rs` explicit checks):**
     - `object_delete_state` (`:368-386`): add `refuse_master_states(C, s, &sid)?;` right after extracting `sid` (matching every other command in `object_states.rs`).
     - `object_state_add_extra` (`:556-623`): when `extra.id` is provided (non-empty), explicitly validate `validate_id(C, &extra.id)?;` and reject duplicate `extra.id` already present on that state (`bad(C, format!("duplicate extra id {:?}", extra.id))`). Also validate finite/positive `extra.frame`, finite `opacity` in `0..=1`, finite `rotation`, and valid colors/src before pushing, so invalid inputs are rejected even on an already-invalid course where `keep_valid` skips!
     - `object_update_state` (`:135-158`): validate the incoming `StateDef` explicitly before overwriting `*target = state` — check name matches/not `"normal"`/`"hidden"`, mutually exclusive `field`/`clear_field` pairs (`fill_style`/`clear_fill_style`, `outline`/`clear_outline`, `shadow`/`clear_shadow`, `glow`/`clear_glow`, `crop`/`clear_crop`, `image_shape`/`clear_image_shape`), valid colors, finite `opacity` (`0..=1`), finite `rotation`, unique/valid `extra.id`s and valid extras (reuse the same helper as `object_state_add_extra`). Keep `keep_valid(s, was_valid)?;` as a backstop.
  2. **Item 10 (Button label uses state text `runs` and `text_style`):**
     - Extend `Visual::Button` (`compose.rs:328-337`) with `runs: Vec<ResolvedTextRun>` (empty when plain label without state runs, or always resolved when state sets `runs` / `text_style`).
     - In `compose_object_opts` `ObjectKind::Button` (`compose.rs:1955-2015`):
       - Resolve effective button `TextStyle` layering `state_overrides.text_style` on top of base `style` (falling back to `coursecraft_course::button_default_style` when neither sets a `TextStyle`).
       - If `state_overrides.runs` is non-empty, resolve runs via `resolve_text_runs` using that effective style (for runs with `run.color.is_none()` on an unstyled button, mark/preserve auto-contrast ink against the effective hover/down fill, or resolve against the resolved fill/slide background). Keep `label` populated from the concatenated run text so `item_text` (`access.rs:2826`) and any `label` consumers read the state text accurately.
       - Update `fill_item_variables` (`compose.rs:3960`) to run `%var%` substitution on every run in `Visual::Button { runs, .. }` in addition to `label`.
       - Update `paint/mod.rs:1291-1356` to pass `runs` (when non-empty) to `paint_text_with_options(...)` using the resolved button alignment/wrap/insets/direction.
  3. **Item 11 (`position_in_expanded` over preview subset):**
     - Add `pub fn position_in_slides(course: &Course, slides: &[&Slide], draw_seed: u32, id: &str) -> Option<usize>` in `crates/logic/src/draw.rs` (or add `draw_seed: u32` to `position_in_expanded`):
       1. First check `if let Some(pos) = slides.iter().position(|s| s.id == id) { return Some(pos); }`.
       2. Otherwise walk `play_order_with_origin(course, draw_seed)` (`draw.rs:43-73`): find the first entry whose `origin_draw` has `draw_slide.id == id` AND whose drawn bank slide `bank_slide.id` appears in `slides`, returning that slide's index in `slides` (or `None` when the draw was omitted from the preview subset!).
     - Update `Player::slide_position` (`crates/logic/src/lib.rs:1767-1769`) to call `draw::position_in_expanded(self.course, &self.slides, self.st.draw_seed, id)`.
- **Tests to add:**
  - `crates/engine/src/m29_state_commands_tests.rs`: `object.delete_state` refuses master slides; `object.state_add_extra` rejects invalid/duplicate `extra.id` even on an already-invalid course; `object.update_state` rejects mutually exclusive `fill_style`+`clear_fill_style`, bad colors, and duplicate extra ids even on an already-invalid course.
  - `crates/render/src/m29_state_resolver_tests.rs`: button state with `runs` (and `%var%` inside a state run) composes and substitutes runs, updates `Visual::Button.label` for accessibility, and `state_overrides.text` without `runs` overrides lower-layer `runs`.
  - `crates/logic/src/preview_subset_tests.rs`: jumping to, scene-jumping to, and lightboxing a draw slide ID in a partial preview subset (a) when the draw is omitted -> sets `preview_boundary_hit` instead of jumping to the wrong slide; (b) when the draw IS included alongside skipped earlier slides -> lands on the exact drawn slide in `self.slides`.
- **Docs to update:** `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Watch `Visual::Button` pattern matches across `crates/render/` and `crates/ui-egui/` tests. Wasm-safe (L2/L3/L5).

---

### S6 — Runtime Semantics: `prevent_base_clicks` on Questions (`N118(c)`), Lightbox Safe Resume (`N3`), and Lightbox Resume Test

- **Scope:** Items **12a (`N118(c)`)**, **12b (`N3`)**, **16**
- **Files and functions:**
  - `docs/spec/triggers.md`: `## Clicks` (`:76`), `## Lightboxes` (`:320`), `## Layers` (`:373`), `## Questions` (`:497-533`), `## Suspend and resume` (`:671`), `### Keyboard access` (`:729-740`).
  - `crates/logic/src/lib.rs`: add `pub fn base_clicks_prevented(&self) -> bool`.
  - `crates/logic/src/run/questions.rs`: `select_choice` (`:11-73`), `text_entered` (`:82-107`), `sequence_moved` (`:109-131`), `match_selected` (`:133-174`), `hotspot_clicked` (`:176-228`), `hotspot_marker_removed` (`:230-255`).
  - `crates/logic/src/run/intersections_drag.rs`: `drag_dropped` (`:86-244`).
  - `crates/logic/src/run/mod.rs`: `base_clicks_prevented` (`:2522-2527`), optional parity check on `marker_toggled` (`:2314-2358`).
  - `crates/logic/src/run/navigation.rs`: extract `show_locked_question_outcome_layer` from `enter_slide_inner` (`:248-282`) and call from `enter_lightbox_slide` (`:396-452`).
  - `crates/render/src/focus.rs`: `build_list_with_visibility` (`:572`), `question_controls` (`:634-713`).
  - `crates/render/src/view.rs`: `open_drop_targets` (`:841-859`), drag-item drag start (`:377-394`), `hover_cursor_icon` (`:1509-1544`).
  - `crates/logic/src/suspend/v2_tests.rs`: add lightbox resume regression tests.
- **Exact change:**
  1. **Spec first (`docs/spec/triggers.md`):**
     - Under **Questions** & **Layers**, specify that while a visible layer has `prevent_base_clicks: true`, all base-layer question inputs (`select_choice`, `text_entered`, `sequence_moved`, `match_selected`, `hotspot_clicked`, `hotspot_marker_removed`, `drag_dropped`) are ignored silently (no warning, no state change), and base question controls leave keyboard focus, accessibility, hover cursors, and drag pick-up — the exact same rule as base objects.
     - Under **Lightboxes** (`:320`) and **Safe resume on answered questions** (`:671`), unify the rule: entering a locked, already-answered question slide (whether directly or via `lightbox_slide`, outside review mode) shows its outcome layer by the same Safe Resume rule.
  2. **`N118(c)` in `coursecraft-logic`:**
     - Expose `pub fn base_clicks_prevented(&self) -> bool` on `Player` (delegating to `self.current_slide_ref().is_some_and(|s| self.base_clicks_prevented(s))`).
     - At the top of `select_choice`, `text_entered`, `sequence_moved`, `match_selected`, `hotspot_clicked`, `hotspot_marker_removed`, and `drag_dropped` (after locating `slide`), if `self.base_clicks_prevented(slide)` return immediately with no warning and no state mutation.
     - (Also check `marker_toggled` at `run/mod.rs:2314`: if the marker is on the base layer (`owner.is_none()`) and `self.base_clicks_prevented(slide)`, silently ignore — consistent with `Clicks` and `Input objects`.)
  3. **`N118(c)` in `coursecraft-render`:**
     - In `focus.rs:572`, gate `question_controls` on `!player.base_objects_hidden() && !player.base_clicks_prevented()` (this also automatically omits base question controls from `access.rs:798-813` while blocked).
     - In `view.rs`, gate `open_drop_targets` (`:841`), `Hit::DragItem` drag start (`:377`), and `hover_cursor_icon` (`:1509`) for `Hit::Choice | Hit::SequenceMove | Hit::HotspotImage | Hit::DragItem` on `!player.base_clicks_prevented()`.
  4. **`N3` in `coursecraft-logic`:**
     - Extract `fn show_locked_question_outcome_layer(&mut self, slide: &Slide, q: &mut Queue, out: &mut Vec<Effect>)` from `enter_slide_inner` (`navigation.rs:248-282`), checking `if self.is_reviewing() { return; }`.
     - Call `self.show_locked_question_outcome_layer(slide, q, out)` in both `enter_slide_inner` and `enter_lightbox_slide` right after `push_timeline_starts(q, None)` (and before `check_intersections(q)`).
  5. **Item 16 (`0.4.0 3.7f` test):** Add comprehensive suspend/resume-while-lightbox-open tests in `crates/logic/src/suspend/v2_tests.rs` (testing both `cc2:` and `cc1:`, plus variable/state/visited persistence from inside the lightbox while returning to `base_slide` with `lightbox_open() == false`, and an `LmsBridge` test confirming `cmi.location` stays on the base slide).
- **Tests to add:**
  - `crates/logic`: all 7 question inputs silently ignored (0 warnings, unchanged state) while a visible layer has `prevent_base_clicks: true`, and work again once that layer hides.
  - `crates/render`: `FocusManager` and `build_access_tree` omit base question controls and `hover_cursor_icon` returns `Default` while `prevent_base_clicks` is active.
  - `crates/logic`: opening an already-answered locked question slide in a lightbox shows its `correct_layer` / `incorrect_layer` / per-choice `feedback_layer` (and does NOT show it when unlocked or reviewing).
  - `crates/logic/src/suspend/v2_tests.rs` & `crates/lms/src/tests.rs`: item 16 lightbox suspend/resume regression tests.
- **Docs to update:** `docs/spec/triggers.md`, `CHANGELOG.md`.
- **Risk:** **Medium.** Runtime contract change — check all existing logic/render/lms tests to ensure no test expects selecting a choice beneath a `prevent_base_clicks` layer or expects a locked question in a lightbox to have 0 visible layers. Wasm-safe (L2/L3).

---

### S7 — Web Player `visibilitychange` Resume, LMS Status Override, and LTI Hardening

- **Scope:** Items **13**, **14**, **15** (Group D part 3)
- **Files and functions:**
  - `apps/coursecraft-player/src/web_resume.rs`: `register_page_hide` (`:234-248`, rename/extend to register both `pagehide` and `visibilitychange`), add pure unit-testable `should_save_on_visibility(hidden: bool) -> bool` / callback helper.
  - `crates/lms/src/bridge.rs`: `LmsBridge` struct (`:450-453`), `with_lms_status` (`:504-507`), `start` (`:535-555`).
  - `apps/coursecraft-lti/src/server.rs`: `Shared.tokens` (`:70`), `launch` (`:343-348`), `url_origin` (`:645-663`), `parse_origin` (`:665-686`), `score` (`:724-736`), `ags_token` (`:828-882`).
  - `apps/coursecraft-lti/src/http.rs`: `Response::set_state_cookie` (`:254-262`), add `Response::clear_state_cookie`.
  - `apps/coursecraft-lti/src/tests.rs`: `read_response` (`:195-200`, multi-header `Set-Cookie` collection) and `session_cookie_from_headers` (`:1213-1221`).
  - `docs/spec/triggers.md`: line `:670` (web `localStorage` save triggers).
- **Exact change:**
  1. **Item 13 (`visibilitychange` in web player):**
     - In `apps/coursecraft-player/src/web_resume.rs:234-248`, register a `"visibilitychange"` event listener on `window.document()` alongside `"pagehide"` on `window`. Inside the callback, check `document.hidden()` (already available via `web-sys` `"Document"` feature in `apps/coursecraft-player/Cargo.toml:30`, zero Cargo.toml change needed — or add `"VisibilityState"` if preferred) and invoke `save_callback()` when `true`. Store/forget the closure cleanly just as `"pagehide"` does.
     - Update `docs/spec/triggers.md:670` to read `"after each slide change, when the page becomes hidden (visibilitychange), and on pagehide"`.
     - *(Note on 0.4.0 3.7b: verified that `storage_key` intentionally stays `coursecraft:resume:{course.id}` because `cc2:` already embeds `build_id` and performs cross-build lenient progress import on republish — adding a build fingerprint to the key would break that feature.)*
  2. **Item 14 (`with_lms_status` preserved in `start`):**
     - In `crates/lms/src/bridge.rs:450-453`, add `lms_status_override: Option<LmsStatus>` (default `None`) on `LmsBridge`.
     - `with_lms_status` (`:504-507`) sets both `self.lms_status_override = Some(lms_status)` and `self.lms_status = lms_status`.
     - `start` (`:550-554`) computes `self.lms_status = self.lms_status_override.unwrap_or_else(|| course.editor.last_publish.as_ref().map_or(LmsStatus::Auto, |p| p.lms_status));`. This preserves even an explicit `.with_lms_status(LmsStatus::Auto)` over a course's `last_publish`.
  3. **Item 15 (LTI 1.3 hardening):**
     - **Origin comparison (`server.rs:645-686, 724-736`):** Add `parse_origin_header(raw: &str) -> Option<(String, String, u16)>` that validates an RFC 6454 `Origin` header (rejects empty, `"null"`, `@`, `\`, control chars, and any path/query/fragment), lowercases scheme+host, and normalizes default ports (`http`→80, `https`→443). Compare `parse_origin_header(origin)` against `parse_origin(&shared.cfg.tool_url)`. Document in a comment why missing/`null` `Origin` returns `403 Forbidden`: `/lti/score` is CourseCraft's browser-player cookie-authenticated (`SameSite=None`) JSON POST endpoint (not the platform-to-tool LTI launch POST), so requiring a matching `Origin` header is the standard CSRF defense (already pinned by `a4_8_score_csrf_auth_and_json_validation`).
     - **AGS token cache key (`server.rs:70, 828-882`):** Replace `BTreeMap<Vec<String>, CachedToken>` with `BTreeMap<TokenCacheKey, CachedToken>` where `#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)] struct TokenCacheKey { issuer: String, token_url: String, client_id: String, scopes: Vec<String> }`, populated from `shared.cfg` (issuer, `auth_token_url`, `client_id`) + sorted/deduped scopes.
     - **Clear state cookie after launch (`http.rs:254-262`, `server.rs:343-348`):** Add `pub fn clear_state_cookie(&mut self, path: &str)` on `Response` emitting `Set-Cookie: cc_lti_state=; Path={path}; Max-Age=0; HttpOnly; Secure; SameSite=None; Partitioned`. Call it right after `response.set_session_cookie(...)` in `launch` (`server.rs:347`).
     - **Test harness update (`apps/coursecraft-lti/src/tests.rs:195-200`):** Extend `TestResponse` in `read_response` to also collect `set_cookies: Vec<String>` (so emitting two `Set-Cookie` headers doesn't overwrite `headers["set-cookie"]`), and update `session_cookie_from_headers` / cookie assertions to scan all `Set-Cookie` values.
- **Tests to add (and existing tests to update):**
  - Update `apps/coursecraft-lti/src/tests.rs` `read_response` / `session_cookie_from_headers` for multi-header `Set-Cookie` (reason: `launch` now emits both `cc_lti` set and `cc_lti_state` clear).
  - Add in `apps/coursecraft-player/src/web_resume.rs`: test `visibilitychange` hidden saves latest state while visible does not.
  - Add in `crates/lms/src/tests.rs`: `with_lms_status(LmsStatus::PassedIncomplete)` (and explicit `with_lms_status(LmsStatus::Auto)` over a course configured with `PassedFailed`) survives `start()`.
  - Add in `apps/coursecraft-lti/src/tests.rs`: Origin check accepts `https://tool.example:443` when `tool_url` is `https://tool.example/app`, rejects wrong port / path-bearing `Origin` / missing `Origin`; AGS token cache separates entries by `(issuer, token_url, client_id, scopes)`; `launch` response emits `cc_lti_state=; ... Max-Age=0` with matching `Path`, `HttpOnly`, `Secure`, `SameSite=None`, `Partitioned`.
- **Docs to update:** `docs/spec/triggers.md:670`, `CHANGELOG.md`.
- **Risk:** **Low–Medium.** LTI server is desktop/binary (`coursecraft-lti-server`); `coursecraft-lms` (L4) and `coursecraft-player` stay wasm-safe.

---

### S8 — Accessibility: Decorative-with-Triggers Warning, `RadioGroup` Child Radios, and Link Focus/Order Fixes

- **Scope:** Items **17**, **18**, **19**, **20** (Group E core a11y)
- **Files and functions:**
  - `crates/course/src/validate/slides.rs` / `validate/triggers.rs` & `crates/course/src/audit.rs`: `Audit::check_object` (`:392-406`), `is_interactive` (`:1313-1327`), `has_pointer_trigger` (`:1329-1336`).
  - `crates/render/src/compose.rs`: `link_group_rect` (`:93-122`), add `pub fn link_group_corners(item: &DrawItem, link_index: usize) -> Option<[egui::Pos2; 4]>` and `pub fn link_group_bounds(item: &DrawItem, link_index: usize) -> Option<egui::Rect>`.
  - `crates/render/src/focus.rs`: `ExternalFocus` (`:196-209`), `process_external` (for radio option selection), `build_list_with_visibility` (`:481-576`), `FocusManager::paint` (`:2466-2501`), `target_rect` (`:2679-2684`).
  - `crates/render/src/access.rs`: `build_access_tree` (`:616-655`), `push_layer_nodes` (`:850-881`), `push_base_nodes` (`:883-957`), `content_node` (`:1503-1506`), `input_access_node` (`:1827-1837`), `target_node` (`:1912-1951`), `push_link_nodes` (`:2924`).
  - `apps/coursecraft-player/src/a11y.rs`: `create_element` (`:685,760-764`), `update_element` (`:875-880`), `update_common_attributes` (`:1086-1087`), child radio reconciliation + `change` handler.
  - `docs/spec/triggers.md`: `### Web access` table (`:808, :829`).
- **Exact change:**
  1. **Item 17 (`0.4.2 L5` — Decorative object with triggers):**
     - **In `crates/course/src/validate/slides.rs` (warning pass, gated by `!cx.skip_warnings`):** Warn (`Severity::Warning`) whenever a `decorative: true` object on a slide (base or layer) has an enabled trigger targeting it (`Event::Click`, `HoverStart`, `HoverEnd`, or `KeyPressed { object: Some(id), .. }`) — never warn for disabled triggers (`trigger.disabled == true`) and never warn for a decorative non-triggered icon inside an interactive group (whose trigger targets the group id). Message clearly explains that keyboard and screen-reader users cannot reach a decorative object. Focus order (`focus.rs`) stays unchanged.
     - **In `crates/course/src/audit.rs:1313-1336`:** Extend `is_interactive` / `has_pointer_trigger` to also detect `Event::KeyPressed { object: Some(id), .. }`, `ObjectKind::Video`, and text/shape/path/table runs carrying a `Link`, closing the gaps between `audit.rs` and `focus.rs`.
  2. **Item 18 (`N114` — `RadioGroup` child radio elements in web player a11y):**
     - Keep `FocusTarget::Object(id)` on the desktop canvas `FocusManager` (preserving existing desktop Tab/arrow behavior) and add `ExternalFocus::RadioSelect { object: String, value: String }` in `crates/render/src/focus.rs` (which emits `Input::SetInputValue { object, value: Value::Text(value) }` and focuses `FocusTarget::Object(object)` — unlike `Activated`, it picks the exact clicked/arrowed option!).
     - In `crates/render/src/access.rs:1503-1506` (`content_node` for disabled `RadioGroup`), also populate `options` and `value` so disabled radios expose their options as disabled rather than empty.
     - In `apps/coursecraft-player/src/a11y.rs`:
       - For `AccessRole::RadioGroup`: render `<fieldset role="radiogroup" aria-label="...">` **without** `tabindex="0"` (remove `AccessRole::RadioGroup` from `update_common_attributes:1086-1087` so Tab doesn't double-stop on container + child!).
       - Inside `update_element` (`:875-880`), reconcile child `<input type="radio">` elements matching `node.options` (with `<legend>` or `aria-label` on `<fieldset>`, unique `name = format!("cc-radio:{slide_id}:{obj_id}")`, per-option `aria-label = label`, `checked = (node.value == Some(val))`, `disabled = node.is_disabled_input()`).
       - Position each child radio to its exact visual band inside the `<fieldset>` (`top = i / n * 100%`, `height = 1 / n * 100%`, matching `paint/controls.rs:734-737`), and attach `change` listener sending `ExternalFocus::RadioSelect { object, value }` + `focusin` listener sending `ExternalFocus::Focused(FocusTarget::Object(id))`. Ignore Left/Right/Up/Down arrows on child radios (native browser radio-group arrow handling, matching `ChoiceRadioGroup`). Clean up stale child elements/closures when options shrink or node unmounts.
       - Extract a pure-Rust option-layout/diff helper compiled under `#[cfg(any(target_arch = "wasm32", test))]` so native `cargo test` verifies option reconciliation, unique `name` generation, checked state, and disabled handling!
  3. **Item 19 (`N117(b)` — Link focus ring follows rotation and flips):**
     - Add `pub fn link_group_corners(item: &DrawItem, link_index: usize) -> Option<[egui::Pos2; 4]>` in `crates/render/src/compose.rs`:
       - Compute unrotated local `rect = link_group_rect(item, link_index)?` (already unions multi-line wrapped spans and handles `TextDirection::Vertical`/`Vertical270`).
       - Transform its 4 corners around `item.rect.center()`:
         - For `Visual::Table` (whose mesh goes through full `MeshPost` including flips at `paint/mod.rs:1689-1728`): apply `flip_point` (for `flip_h`/`flip_v`) and `rotate_point` by `item.rotation`, matching `item_corners`.
         - For `Visual::Text` / `Visual::Shape` / `Visual::Path` (whose text goes through `MeshPost::unmirrored_text()` at `mesh_post.rs:55-68` and hit-tests via `item_link_at` at `compose.rs:1325-1337`): rotate corners around `item.rect.center()` by `text_rotation = if item.flip_h == item.flip_v { item.rotation } else { -item.rotation }`, with **no** mirroring!
     - Add `pub fn link_group_bounds(item: &DrawItem, link_index: usize) -> Option<egui::Rect>` computing the AABB of `link_group_corners`.
     - In `crates/render/src/focus.rs:2466-2501` (`FocusManager::paint`), handle `FocusTarget::Link { object, link_index }` in the oriented-quad branch using `compose::link_group_corners(item, *link_index)` -> `draw_ring_corners(...)`.
     - In `crates/render/src/access.rs:1921` and `:2924`, use `compose::link_group_bounds` so DOM `<a>` hit rects align with rotated/flipped link positions too.
  4. **Item 20 (`N117(e)` — Links on triggerless text follow focus order):**
     - In `crates/render/src/access.rs`:
       - Track `emitted_links: HashSet<(String, usize)>` in `build_access_tree` (`:616-655`).
       - In Step 2 (`:617-645`, explicit `focus_order` loop): instead of skipping non-`FocusTarget::Object` targets, also handle `FocusTarget::Link { object, link_index }` when `slide.object(object)` has `focus_order.is_some()` — emit `target_node(...)` into `nodes` in exact `list` order and insert `(object.clone(), *link_index)` into `emitted_links`.
       - In `push_base_nodes` (`:895-908`) and `push_layer_nodes` (`:863-871`), when emitting non-interactive content objects, emit their `AccessRole::Text` content node as today, but **defer** non-ordered link-only `FocusTarget::Link`s (or emit them at the exact point `focus.rs:533-567` places them — after `question_controls` and unordered `keyboard_objects`, OR check: if a slide has ONLY a link-only text box with no `focus_order`, it still appears right after its `AccessRole::Text` node, preserving `text_links_are_announced_as_links_after_their_object`!). Always skip any `(obj_id, idx)` already in `emitted_links` so links are never duplicated, and guarantee the invariant `targets(&tree) == frame.focus().list()`!
- **Tests to add:**
  - `crates/course/src/validate/` & `audit/tests.rs`: decorative object with Click/Hover/KeyPressed trigger emits a `validate()` warning (not an error, so `is_playable()` stays `true`) and an `audit()` error; disabled triggers and decorative icons inside interactive groups emit neither.
  - `crates/render/src/focus/tests.rs` & `apps/coursecraft-player/src/a11y.rs`: `ExternalFocus::RadioSelect` sets exact option value; `a11y` radio-option reconciliation helper tests; `access/tests.rs` verifies disabled `RadioGroup` retains options.
  - `crates/render/src/focus/tests.rs` & `compose` tests: `link_group_corners` on rotated (`45°`, `90°`), `flip_h`, `flip_v`, and `flip_h+flip_v` text/shape/table objects matches `item_link_at` hit-testing and painted quad geometry.
  - `crates/render/src/access/tests.rs`: link-only text object with `focus_order: Some(1)` appears before an unordered button (`targets(&tree) == frame.focus().list()`), and without `focus_order` still matches `frame.focus().list()` with zero duplicate links.
- **Docs to update:** `docs/spec/triggers.md:808, 829` (update RadioGroup DOM description: `<fieldset role="radiogroup">` with child `<input type="radio">` elements and no container `tabindex="0"`), `CHANGELOG.md`.
- **Risk:** **Medium.** Pay close attention to `text_links_are_announced_as_links_after_their_object` (`access/tests.rs:150-190`) and `m67_s4_mc_tf_likert_choices_nest_in_radiogroup_with_shared_name` (`access/tests.rs:2495`). Wasm-safe (L1/L3/player).

---

### S9 — Localization (`tl!`), Consistent `"Colour"` Spelling, Pluralization, Unicode Icon Cleanup, and Dialog Close Footers

- **Scope:** Items **21**, **39** (combined deliberately so `"Colour"` standardization happens once alongside `tl!` key creation!)
- **Files and functions:**
  - `crates/ui-egui/src/properties/media.rs`: all ~22 raw strings (`:65-75,95,109,117,124,139,149,156,166,218-226,283-296,506-555,591-610`).
  - `crates/ui-egui/src/properties/inputs.rs`: remove double-`tl!` at `:684`, wrap all ~28 raw strings (`:31,220,243,306-316,418-422,444,536-548,598-650,671-689,740-763,817-827,880-893,929-940,1009-1090`), replace Unicode `"✕"`/`"↓"`/`"↑"` buttons at `:1023,1032,1040` with Phosphor `icon_button_danger` (`Icon::Trash`/`Icon::X`) / `icon_button` (`Icon::ArrowDown`, `Icon::ArrowUp`).
  - `crates/ui-egui/src/properties/mod.rs`: wrap `inspector_section_header` (`:1683-1686`) and `swatch_row` (`:1946`) in `tl!`; convert `inspector_row_state` (`:1572`) and `inspector_row_inner` (`:1629`) to `craft_i18n::fmt(tl!(...), ...)`; wrap all remaining raw strings (`:1760-1761,1828-1860,1901-1906,3219-3282,3300-3306,3418-3420,3480-3503,3683-3729,3768-4052,4306-4520,5134-5944,6217-6344`).
  - `crates/ui-egui/src/properties/shape_text.rs`: replace Unicode `"×"`/`"↓"`/`"↑"` buttons at `:872,892,912,3194,3202,3211` with Phosphor `icon_button_danger` / `icon_button`; fix `"No Color"`/`:1622`, `"Color"`/`:2050`.
  - `crates/ui-egui/src/grid_panel.rs`: replace `ui.small_button("×")` (`:97`) with `widgets::icon_button_danger(ui, Icon::X, tl!("Remove this guide"))` (min 24 px hit target).
  - `crates/ui-egui/src/record_narration.rs`: wrap all ~18 raw strings (`:63,110,150,161-163,205-211,234-286,382-410`) in `tl!` / `fmt` (pass `tl!("Microphone")` to both `Form::new` and `Form::row`; keep `.id(...)` stable at `:151`).
  - `crates/ui-egui/src/states.rs`: wrap all ~40 raw strings (`:133,173-187,227-281,523-525,824,954-1067,1111-1398,1469,1508-1658`) including `"+ Add state"` (`:1469`) and `I18N.trn` for state counts (`:1166-1168`).
  - `crates/ui-egui/src/clipboard.rs`: `paste_slides` (`:1010-1017`) and `paste_one_slide` (`:962-964`) — use `I18N.trn` (`"Pasted 1 slide"` / `"Pasted {n} slides"`, and pluralized skipped triggers).
  - `crates/ui-egui/src/properties/slide.rs`: `:548-550` — fix `format!("{slide_count} slides")` via `I18N.trn` (`"1 slide"` / `"{n} slides"`).
  - **Consistent UK `"Colour"` spelling** across user-facing strings (never JSON/command keys!): `ribbon/spec.rs:826,1954,1964,2644,2756,2839,3520`, `ribbon/mod.rs:2014`, `ribbon/contextual.rs:793`, `theme_dialog.rs:300,335`, `text_styles_ui.rs:271-300`, `icon_ui.rs:442,493`, `properties/mod.rs:1760-1761,4017`, `properties/inputs.rs:663`, `properties/shape_text.rs:1622,2050`.
  - **Close footers (`Dialog::show_with_footer`):**
    - `crates/ui-egui/src/media_library.rs:111-121`: add `dialog.footer(|ui| ...)` with right-aligned `Close` button (`tl!("Close")`).
    - `crates/ui-egui/src/preferences.rs:112-251`: switch `.show(...)` to `.show_with_footer(...)` with `dialog.body(...)` + `dialog.footer(...)` (`Close`).
    - `crates/ui-egui/src/version_history.rs:75-133`: switch `.show(...)` to `.show_with_footer(...)` with `dialog.body(...)` + `dialog.footer(...)` (`Close`).
  - *(Note: `anim_panel.rs:629` `.suffix("×")` is intentionally left untouched as it is a multiplier symbol `1×`, not a close glyph.)*
- **Tests to add (and existing tests to update):**
  - **Update** any UI tests in `crates/ui-egui/src/` asserting old US spelling (`"Font Color"`, `"Colors"`, `"No Color"`, `"Recolor"`, `"Outline Color"`, `"Background Color"`, `"Pen Color"`, `"Text color"`, `"Add color"`, `"Pick a color"`) — *reason: intentional house-spelling standardization to UK `"Colour"` (item 39)*.
  - **Add in `crates/ui-egui/src/i18n_tests.rs`:** pseudo-locale (`Lang::PSEUDO`) tests drawing Format/Media/Inputs properties, `record_narration`, and `states` tabs, asserting key labels appear wrapped in `⟦…⟧` and NOT unwrapped or double-wrapped (`⟦⟦…⟧⟧`).
  - **Add:** clipboard singular/plural paste toast tests (`"Pasted 1 slide"` vs `"Pasted 2 slides"`), `properties/slide.rs` `"1 slide"` test, and Close footer presence/click tests for Media Library, Preferences, and Version History.
- **Docs to update:**
  - `docs/ui/localization.md`: record the house English spelling rule (`UK English: Colour, Centre, Behaviour`) under `## Rules for code`.
  - `docs/ui/ribbon.md`, `docs/ui/contextual-tabs.md`, `docs/ui/shell-panels-dialogs.md`, `docs/ui/feature-parity.md`: update renamed US `"Color"`/`"Recolor"` control labels to `"Colour"`/`"Recolour"` (no status mark count changes).
  - `CHANGELOG.md`.
- **Risk:** **Low.** Mechanical, high-touch across `ui-egui`; watch double-`tl!` on `inspector_row` and test text lookups when renaming `"Color"` → `"Colour"`. Wasm-safe (L6).

---

### S10 — Editor Menus, Web Shortcuts, Web Parity (Theme / Gating / Download Notice), Symbol Picker, and Inline-Edit Escape

- **Scope:** Items **22**, **23**, **24a**, **25**, **26**, **27** (Group F minus `[LARGE]` IndexedDB autosave)
- **Files and functions:**
  - `crates/ui-egui/src/menu.rs`: `show_menu_bar` (`:677, 701-724` Open recent, `:823-826` CSV import, `:906-910` Quit, `:1116-1119` Connect AI agent), `render_registry_menu_item` (`:2071-2077` Settings tabs).
  - `crates/ui-egui/src/ribbon/mod.rs`: `UiAction::ImportQuestions` (`:401`), `UiAction::ConnectAgent` (`:434`), `UiAction::Player` (`:572`); `crates/ui-egui/src/file_page.rs`: `Course Info…` (`:406`).
  - `crates/ui-egui/src/toolbar.rs`: `label_threshold` (`:405-409`), Publish button (`:519-535`), Format Painter label (`:585-592`).
  - `crates/ui-egui/src/shortcuts.rs`: `ShortcutAction::NewCourse` (`:60`), `handle_file_shortcuts` (`:878-882`), `build_shortcut_groups` (`:334-337`).
  - `crates/ui-egui/src/insert_text.rs`: `SYMBOL_GROUPS` (`:32-91`).
  - `crates/ui-egui/src/canvas/inline_edit.rs`: `draw_inline_edit` (`:2387-2391`).
  - `apps/coursecraft/src/wasm_app.rs`: `should_prevent_browser_file_shortcut` (`:35-49`), `run_main` (`:120-163`), `perform_web_save` (`:359-385`); `apps/coursecraft/src/web_state.rs`; `apps/coursecraft/src/main.rs`: `web_unsaved_changes_modal` (`:1329`); `apps/coursecraft/Cargo.toml:53` (add `"Storage"` to `web-sys` features for persisting one-time notice dismissal if desired).
- **Exact change:**
  1. **Item 22 (`0.4.0 4.4`):**
     - `menu.rs:2071-2077`: when clicking `"course.update"`, set `editor.ui.course_settings.tab = CourseSettingsTab::General`; `"course.set_player"` → `CourseSettingsTab::Player`; `"course.set_quiz"` → `CourseSettingsTab::Quiz` (and clear `open_resources = false`). Also set `CourseSettingsTab::Player` in `ribbon/mod.rs:572` and `CourseSettingsTab::General` in `file_page.rs:406`.
     - `menu.rs:701-724`: when `!desktop_file_ops` (web), either hide the dead `"Open recent"` row (matching the base plan's *"works or is hidden where it cannot"*) or disable it with the accurate tooltip `tl!("Recent files are desktop-only")` instead of the stale `FILE_OPS_DISABLED_MSG`.
     - `toolbar.rs:519-535`: decouple Publish visibility from `editor.file_ops_available` so Publish always renders on the old toolbar on web too (enabled when `editor.publish_available`, disabled with reason when `!editor.publish_available`, matching the ribbon).
     - `toolbar.rs:588`: rename `"Paint"` to `tl!("Format Painter")` (matching `ribbon/spec.rs:677`) and adjust `label_threshold` (`:405-409`) if needed so the 1280×800 fit test passes without overlap.
  2. **Item 23 (`0.4.2 R6` — Web New Course shortcut):**
     - Support **`Ctrl+Alt+N`** (zero conflicts across CourseCraft, not hijacked by browsers, avoids macOS Option dead-key and Windows Alt key-tips) in `handle_file_shortcuts` (`shortcuts.rs:878-882`) alongside `Ctrl+N`.
     - Display `"Ctrl+Alt+N"` on `cfg(target_arch = "wasm32")` (and `"Ctrl+N"` on desktop) in `shortcut_for_action(ShortcutAction::NewCourse)` (`shortcuts.rs:60`) so `File ▸ New`, File backstage, and the Keyboard Shortcuts sheet automatically show the working shortcut on web! Update `wasm_app.rs:35-49` to allow `Ctrl+Alt+N` through cleanly and call `prevent_default()`.
  3. **Item 24a (One-time web save notice):**
     - Add `download_notice_shown: bool` (and `show_download_notice: bool`) to `WebUnsavedState` (`apps/coursecraft/src/web_state.rs`). On the first `perform_web_save()` (`wasm_app.rs:359-385`), if `!download_notice_shown` (and not previously dismissed in `localStorage` key `"coursecraft:web_save_notice_seen"`), show a concise dismissible notice banner/modal (`tl!("Saved as a download. In the browser, this downloaded .ccraft file is your only copy — keep it safe.")`) and mark it seen once dismissed.
  4. **Item 25 (Web theme sync & desktop-only menu/ribbon gating):**
     - In `apps/coursecraft/src/wasm_app.rs:120-163`, call `editor.set_theme_pref(ThemePref::System)` right after `Editor::new(course)` so `View ▸ Theme` matches the actual rendered theme at startup.
     - In `apps/coursecraft/src/main.rs:1329`, replace `resolve_web_theme(ui.ctx())` with `self.editor.theme_pref.resolve(ui.ctx())` so web modals respect manual theme changes.
     - Gate `CSV import` (`menu.rs:823` & `ribbon/mod.rs:401`), `Quit` (`menu.rs:906`), and `Connect an AI agent…` (`menu.rs:1116` & `ribbon/mod.rs:434`) on `desktop_file_ops` / `editor.automation_available` (drawn disabled with clear `tl!` reasons on web, matching `file_page.rs`).
  5. **Item 26 (`M39 A5` — Larger symbol picker set):**
     - Expand `SYMBOL_GROUPS` (`crates/ui-egui/src/insert_text.rs:32-91`) as a plain list across `"Common"` / `"Punctuation & Currency"`, `"Arrows"`, `"Shapes and check marks"`, and `"Maths"` (keep `"Maths"` at index 3 or update `m39_i_insert_tests.rs:371` intentionally!).
     - **CRITICAL:** Include ONLY characters verified by `coursecraft_media::text_metrics::bundled_fonts_can_draw(ch)` (both `Inter-Regular.ttf` and `SymbolsFallback.ttf`, e.g., `✕ ✔ ✗ ★ ☆ ◀ ▶ ▲ ▼ ◆ ◇ ○ ■ □ ↖ ↗ ↘ ↙ ↔ ↕ ⇐ ⇒ ⇔ ± × ÷ ≠ ≤ ≥ ≈ ∞ √ ∑ π µ ° ¢ £ € ¥ ₹ ₿ § ¶ † ‡ • … — – « » ‹ › „ “ ” ‘ ’`) — if any desired core math/arrow glyph is missing from both bundled fonts, either stick to the verified glyph subset already in `Inter-Regular.ttf` + `SymbolsFallback.ttf` (zero font asset churn, `every_offered_symbol_is_drawn_by_the_bundled_fonts` stays green!) or note which glyphs exist.
  6. **Item 27 (Owner decision — Escape keeps text in inline edit):**
     - In `crates/ui-egui/src/canvas/inline_edit.rs:2387-2391`, merge `escaped` into the commit branch:
       `if escaped || cmd_enter || button_enter || clicked_outside { commit_inline_edit(editor); }`
     - Leave all 5 defensive `cancel_inline_edit` bail-outs (`:2018, 2022, 2027, 2052, 2091`) intact.
- **Tests to add (and existing tests to update):**
  - **Update** `crates/ui-egui/src/toolbar_menu_tests.rs:221, 257`: `"Paint"` → `"Format Painter"` (reason: item 22d). Verify `desktop_toolbar_fits_without_overlap_when_publish_is_visible` (`:38`) still passes.
  - **Update** `crates/ui-egui/src/toolbar_menu_tests.rs:835-844` (`web_mode_disables_desktop_only_import_and_export_items_with_tooltips`): assert `Questions from spreadsheet (CSV)…`, `Quit`, and `Connect an AI agent…` are disabled with tooltips when desktop-only ops are unavailable (reason: item 25).
  - **Update** comment in `crates/ui-egui/src/m39_i_insert_tests.rs:498`.
  - **Add:**
    - Settings menu items open `General`, `Player`, `Quiz` tabs respectively.
    - `Ctrl+Alt+N` triggers `EditorRequest::New` (and doesn't fire inside modal dialogs).
    - `WebUnsavedState` triggers the one-time download notice on first save and not on subsequent saves.
    - Web startup sets `editor.theme_pref == ThemePref::System`; manual theme switch applies to web modal.
    - `every_offered_symbol_is_drawn_by_the_bundled_fonts` passes with the expanded `SYMBOL_GROUPS` (asserting expanded counts in Arrows, Shapes/check marks, Maths, Currency/Punctuation).
    - Inline edit Escape test: type new text, press `Escape`, assert text is committed and `Undo` restores original text in 1 undo step, while object stays selected until a second `Escape`.
- **Docs to update:** `docs/ui/ribbon.md:213`, `docs/ui/feature-parity.md:100` (updated symbol counts/description), `docs/ui/shell-panels-dialogs.md:155-160` (document inline-edit Escape keeps typed text and `Ctrl+Alt+N` on web), `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Watch wasm `cfg` gating and `toolbar_menu_tests.rs:38` toolbar width budget.

---

### S11 — UI/UX Polish: Buttons, Cursors, Hover Fills, Dock Tabs, Disabled Reasons, Empty States, and Selected States

- **Scope:** Items **30**, **31**, **32**, **33**, **35**, **36**, **38** (Group G visual & interaction consistency)
- **Files and functions:**
  - `crates/ui-egui/src/lib.rs`: `quiet_primary_button` (`:700-704`), `destructive_action_button` (`:707-719`).
  - `.fill(TRANSPARENT)` sites: `question.rs:1230,1322,1456,1872,2298`; `variables.rs:327-335`; `canvas/overlays.rs:141-231` (`show_layer_bar`). *(Skip `canvas/inline_edit.rs` — not applicable.)*
  - Plain `"Delete"` sites: `layers.rs:896`; `media_library.rs:216,235,495`; `menu.rs:1932`; `slides.rs:1004,1248,1638,1780,2577,2783,2983`; `states.rs:1044`; `text_styles_ui.rs:243,345`; `version_history.rs:123,165`.
  - Hover cursors: `slides.rs:2172-2177`; `course_map.rs:382`; `layers.rs:559`; `canvas/overlays.rs:574-988` (call `crate::canvas::hit_test::table_border_hit` on hover when a table is selected and `canvas_drag.is_none()`).
  - Hover fills: `slides.rs:1884-1968` (scene header), `:2412-2494` (bank header); `course_map.rs:211-255` (map scene header), `:417-442` (map thumbnail); `media_library.rs:311-379, 653-700` (row & thumbnail hover/selection).
  - Dock tabs: `crates/ui-egui/src/dock.rs:434-456` (`style(ui)`).
  - Disabled reasons: `crates/ui-egui/src/outline.rs:185-217`; `crates/ui-egui/src/icon_ui.rs:97-105, 187-189, 304-310`.
  - Empty states: `variables.rs:629-674` (Built-in filtered); `spell_check.rs:828-833`; `preview.rs:1642-1665` (Effect log); `course_map.rs:141-207`; `media_library.rs:322-328` (filtered).
  - Selected states: `properties/mod.rs:4355-4380, 6329-6372` (Flip H/V + replace `Icon::ArrowsOut` with flip icon if available or keep distinct horizontal/vertical icons); `size_panel.rs:401-431`; `spell_check.rs:829-833`; `canvas/mod.rs:1195-1202` (zoom presets); `ribbon/contextual.rs:293-356, 813-825` (table margins).
- **Exact change:**
  1. **Item 30 (Buttons):**
     - Route `quiet_primary_button` and `destructive_action_button` (`lib.rs:700-719`) through `quiet_button_enabled` (`lib.rs:638-697`, with `QuietTone::Accent` / `QuietTone::Danger`), giving them `hover_fill`, `p.pressed`, `with_pointer`, and `paint_focus_ring` (and fixing the 1-frame lag in `destructive_action_button`).
     - Replace `.fill(Color32::TRANSPARENT)` buttons in `question.rs` (5 `+ Add …` sites) and `variables.rs:327` (`+ Add`) with `quiet_button_enabled(..., QuietTone::Accent, enabled, disabled_reason)`.
     - Replace `show_layer_bar` pills (`canvas/overlays.rs:141-231`) with stateful custom-painted pills (or `Button::selectable` / hover+pressed fill helper) so inactive pills get visible hover/pressed fills and focus rings.
     - Replace all listed plain `"Delete"` buttons (`layers.rs:896`, `media_library.rs:216,495`, `menu.rs:1932`, `slides.rs:1004,1638,2577,2783`, `states.rs:1044`, `text_styles_ui.rs:243,345`, `version_history.rs:123,165`) with `quiet_button_enabled(..., QuietTone::Danger, enabled, reason)` (or menu-row danger hover helper so they turn `p.danger` on hover per `DESIGN.md:277`).
  2. **Item 31 (Hover cursors):**
     - Set `CursorIcon::Grab` on hover (when not actively dragging or renaming) for draggable slide rows (`slides.rs:2172-2177`, including the selected slide!), map thumbnails (`course_map.rs:382`), and layer rows (`layers.rs:559`, while eye/gear sub-buttons keep `PointingHand`).
     - In `canvas/overlays.rs` (hover cursor pass when `editor.ui.canvas_drag.is_none()`), call `table_border_hit` (`canvas/hit_test.rs:559-615`) for the selected table and set `CursorIcon::ResizeColumn` / `CursorIcon::ResizeRow` matching `active_drag_cursor` (`drag_handles.rs:1603-1604`).
  3. **Item 32 (Hover fills):**
     - Scene headers (`slides.rs:1884-1968`), bank headers (`slides.rs:2412-2494`), and map scene headers (`course_map.rs:211-255`): paint `p.hover` on hover / `p.pressed` when pointer down, brighten label text to `p.text`, and call `paint_focus_ring`.
     - Media library rows (`media_library.rs:311-379`): paint full row rect background (`p.accent_subtle` when selected, `p.hover_raised` on hover, `p.pressed` on press) across all 5 columns and highlight `paint_thumbnail` border/fill on hover/selection.
     - Map thumbnails (`course_map.rs:417-442`): match `slides.rs:2174-2175` by adding a subtle hover tint (`p.hover.gamma_multiply(0.18)`), brightening the slide title to `p.text` on hover, and showing a pressed border/tint.
  4. **Item 33 (Light-mode dock tabs):**
     - In `crates/ui-egui/src/dock.rs:434-456` (`style(ui)`), when `coursecraft_render::theme_mode(ui.ctx()) == ThemeMode::Light`, override `style.tab_background = p.app` (`#ECECEE`) and `style.active_background = p.raised` (`#FFFFFF`, or `p.panel` `#F6F6F7` matching normal tabs) so the active tab is lighter than the tab strip instead of darker grey.
  5. **Item 35 (Disabled reasons):**
     - `outline.rs:185-217`: compute `disabled_reason` from `parsed`: `Err(_)` → `tl!("Fix the problems above first")`, `Ok(_)` with 0 slides → `tl!("Add at least one slide to the outline")`.
     - `icon_ui.rs:187-189, 304-310`: preserve `let avail_err = if replacing { None } else { available(editor).err() };` and pick the disabled reason in priority order: `avail_err.map(|r| tl!(r)).unwrap_or_else(|| tl!("Select an icon first"))`.
  6. **Item 36 (Empty states):**
     - `variables.rs:629-674` (Built-in tab): count rendered matches; when `0`, render `tl!("No built-in variable matches the search.")` in `p.text_secondary` instead of blank grid space.
     - `spell_check.rs:828-833`: when `suggestions.is_empty()`, render `tl!("No suggestions")` in `p.text_secondary`.
     - `preview.rs:1642-1665`: when `log.is_empty()`, render `tl!("No effects recorded yet.")` in `p.text_secondary`.
     - `course_map.rs:141-207`: when `map.scenes.is_empty()`, render a centred `p.text_secondary` empty-state note (and per-scene empty note if a scene has 0 slides).
     - `media_library.rs:322-328`: count visible filtered rows; when `0` (while `!rows.is_empty()`), render `tl!("No media files match the filter.")` in `p.text_secondary`.
  7. **Item 38 (Selected states):**
     - `properties/mod.rs:4355-4380` (multi-select) & `:6329-6372` (single-select): render Flip H/V with `widgets::mixed_toggle` / `widgets::icon_toggle` reflecting `eff_flip_h` / `eff_flip_v` (or mixed state across multi-select).
     - `size_panel.rs:401-431`: render Flip H/V with `egui::Button::selectable(active, label)` (showing selected fill when flipped).
     - `spell_check.rs:829-833`: change `ui.selectable_label(false, suggestion)` to `ui.selectable_label(*change_to == *suggestion, suggestion)`.
     - `canvas/mod.rs:1195-1202`: change `ui.button(z.label())` to `ui.add(egui::Button::selectable(editor.ui.zoom == z, z.label()))`.
     - `ribbon/contextual.rs:293-356, 813-825`: read selected cell's (or uniform table's) `margins` into `TableAt` and render `margins_menu` items with `egui::Button::selectable(is_current, text)`.
- **Tests to add:**
  - `crates/ui-egui`:
    - `dock_tests.rs`: expose `pub(crate) fn dock_style(ui: &Ui)` and assert in Light mode `relative_luminance(style.active_background) > relative_luminance(style.tab_background)`.
    - `outline_tests.rs`: empty outline (no errors, 0 slides) shows `"Add at least one slide to the outline"`, not `"Fix the problems above first"`.
    - `icon_ui_tests.rs`: in state-edit mode with an icon selected, Insert button tooltip shows `STATE_LOCK_TOOLTIP`, not `"Select an icon first"`.
    - Empty-state rendering tests for filtered Built-in variables, filtered Media Library, empty Spell suggestions, empty Effect log.
    - Selected-state tests for Flip H/V, Zoom preset, Spell suggestion, and Table Margins.
    - Hover cursor tests for draggable slide/map/layer rows (`CursorIcon::Grab`) and table border hover (`ResizeColumn`/`ResizeRow`).
- **Docs to update:** `docs/ui/shell-panels-dialogs.md:33` (confirm hover `Grab` cursor alongside active drag cursors), `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Broad file touch in `ui-egui`, each change localized and easy to verify via `TestHarness`. Wasm-safe (L6).

---

### S12 — Inspector Overflow, Unified Duration Units (Seconds), and All 13 Neon-Only Polish Fixes

- **Scope:** Items **34**, **37**, **40** (Group G layout, units, and Neon-only items)
- **Files and functions:**
  - **Item 34 (Inspector overflow):** `properties/mod.rs:5586-5594, 5662-5670, 5826-5834, 5936-5945`; `properties/media.rs:504-524`; `properties/inputs.rs:594-661`.
  - **Item 37 (Duration units):** add shared `duration_secs_drag` helper (in `properties/mod.rs` or `widgets.rs`), update `properties/slide.rs:618-640, 941-955, 1137-1163`, `layers.rs:1167-1175`, `properties/inputs.rs:520-532` (Timer duration), `anim_panel.rs:376-397, 604-623`, `ribbon/gallery.rs:796-829`, `timeline.rs:755-766` (and optionally `properties/mod.rs:5765, 6202` + `triggers.rs:3487` for 100% ms-free UI).
  - **Item 40 (all 13 Neon-only fixes):**
    1. `states.rs:828-834, 948-956` (`"Initial"` pill vs active card)
    2. `timeline.rs:585-605` (stray 4×4 pill in dock mode)
    3. `status.rs:491-558` (validation chip open state)
    4. `triggers.rs:2245-2279` (`RowHighlight::Own` crisp left bar + pressed state)
    5. `file_page.rs:208-254` (nav pressed state, selected hover, 2 px left bar, disabled ink `0.58`)
    6. `export_dialog.rs:274-280` (export status banner dismiss `×` button)
    7. `apps/coursecraft/src/updates.rs:490-494` & `desktop_app.rs` (`"Check for updates"` while already checking shows `"Checking for updates…"` status)
    8. `variables.rs:465-474` (invalid variable rename displays `variable_name_error` via `editor.set_error` / inline error)
    9. `eyedropper.rs:138-178, 209-300` (capture screenshot once on entry + on window/zoom/revision change instead of every frame; cancel on right-click `PointerButton::Secondary` + show cancel hint in loupe)
    10. `widgets.rs:452-490` (`toolbar_caret_button` gains enabled variant `toolbar_caret_button_enabled`) & `toolbar.rs:463, 514` (disable both New Slide and Preview carets in Master View with `tl!("Not available in slide masters")`)
    11. `properties/table_chart.rs:60-154` (when `selected_cell.is_none()`, display `"—"` / `tl!("Select a cell")` instead of `"3 of 3"` and disable row/column insert/delete controls with reason)
    12. `media_library.rs:518-521, 767-769` (include `{count}` via `I18N.trn` — `"Deleted 1 file. File operations are not undoable."` / `"Deleted {n} files. File operations are not undoable."`)
    13. `panels.rs:241-258` (`show_floating`: add `.min_width(240.0).min_height(160.0)`).
- **Exact change:**
  1. **Item 34 (Inspector overflow):**
     - Media/Web URL errors (`properties/mod.rs:5586, 5662, 5826, 5936`): move the `"Required"` / `"Must start with https://"` `colored_label(p.danger, tl!(...))` onto a dedicated indented sub-row *below* the `inspector_row` so the full-width `TextEdit` never clips the error message.
     - `show_media_trim_row` (`properties/media.rs:504-524`): split into two clean `inspector_row`s (`"Trim start"` and `"Trim end"`), fitting comfortably inside the 170 px control column (even at `MIN_WIDTH = 260.0`).
     - `show_timer_controls` (`properties/inputs.rs:594-661`): split `B`/`I`/`U` (`inspector_row("Style", ...)`) and `Size` (`inspector_row("Size", ...)`) into two separate rows.
  2. **Item 37 (Unified seconds for durations — storage stays `u32` ms):**
     - Add a shared duration formatter/editor helper (e.g., `format_duration_secs(secs: f64) -> String` showing `min_decimals(1).max_decimals(2)`: `5.0 s`, `0.5 s`, `0.25 s`, and `duration_ms_drag(ui, &mut ms, range_ms, speed_secs) -> Response`).
     - Convert `properties/slide.rs` (Slide Duration `:618-640`, Transition Duration `:941-955`, Motion Path Duration `:1137-1163`), `layers.rs` (Layer Duration `:1167-1175`), and `properties/inputs.rs` (Timer Duration `:520-532`) from `ms` to seconds via the shared helper (clamping and rounding back to `u32` ms on commit; preserve `1..=60_000` ms / `100..=86_400_000` ms model bounds).
     - Align `anim_panel.rs:376,604`, `timeline.rs:755`, and `ribbon/gallery.rs:796` (fixing its `speed(1.0)` → `speed(0.05)`) to the same `min_decimals(1).max_decimals(2)` seconds formatter.
  3. **Item 40 (All 13 Neon-only fixes):**
     - `states.rs:948-956`: paint the `"Initial"` pill with `p.accent_subtle` + `1 px p.accent` stroke and `p.accent_text` ink (distinct from both inactive `p.raised` and active `p.hover` card fills).
     - `timeline.rs:585-605`: compute `tabs` *before* creating the `egui::Frame`; skip the `Frame` entirely when `tabs.is_empty()` (docked mode), eliminating the 4×4 px artifact.
     - `status.rs:523-535`: when `editor.ui.show_validation_window` is `true`, paint the validation chip with `p.accent_subtle` fill and `1 px p.accent` border (still responding to hover/pressed).
     - `triggers.rs:2260-2278`: remove the muddy `p.accent.gamma_multiply(0.20)` full-row double-wash on `RowHighlight::Own`; keep the crisp 3 px left accent bar (and tint only when unselected & unhovered, plus add `p.pressed` on pointer down).
     - `file_page.rs:222-228`: raise disabled ink alpha from `0.45` to `0.58`; add pressed fill (`0.32`), selected-hover (`0.26`/`0.28`), and a 2 px white left indicator bar on the active section.
     - `export_dialog.rs:274-280`: add `widgets::icon_button(ui, Icon::X, tl!("Dismiss"))` on the finished `export_status` banner that sets `editor.ui.export_status = None`.
     - `updates.rs:490-494`: return a small enum or `bool` from `request_check` (e.g., `AlreadyChecking`) so `desktop_app.rs` calls `self.editor.set_status(tl!("Checking for updates…"))` instead of silently no-oping when a check is already in flight.
     - `variables.rs:465-474`: when `variable_name_error(&new, vars)` returns `Some(reason)`, call `editor.set_error(reason)` (or show inline error) instead of silently reverting.
     - `eyedropper.rs:138-178, 209-300`: store `screenshot_requested: bool` + captured viewport rect/revision in eyedropper state; request a screenshot **once** on entry (and re-request only if viewport size or course revision changes), eliminating the per-frame screenshot/repaint loop! Cancel on `PointerButton::Secondary` (right-click) in addition to `Escape`, and show a short `tl!("Click to pick · Right-click or Esc to cancel")` hint below the loupe.
     - `widgets.rs:452-490` & `toolbar.rs:463, 514`: add `toolbar_caret_button_enabled(ui, tooltip, enabled, disabled_tooltip)` and disable both the New Slide caret and Preview caret in Master View.
     - `properties/table_chart.rs:60-154`: when `selected_cell` is `None`, render `"—"` / `tl!("No cell selected")` and disable Delete/Insert Row & Column controls with `tl!("Select a table cell first")`.
     - `media_library.rs:518-521, 767-769`: format delete toast with `I18N.trn` including `{count}` (`"Deleted 1 file. File operations are not undoable."` / `"Deleted {n} files. File operations are not undoable."`).
     - `panels.rs:245-253`: add `.min_width(240.0).min_height(160.0)` to `egui::Window::new(...)` in `show_floating`.
- **Tests to add (and check existing):**
  - Check existing UI tests in `crates/ui-egui/src/` that assert `" ms"` in `properties/slide.rs` / `layers.rs` / `inputs.rs` (update them to `" s"` with reason: item 37).
  - Add targeted tests for:
    - Inspector narrow-width (`260 px`) bounds check: media URL error, trim rows, and timer rows stay inside panel `clip_rect` (zero right-edge clipping).
    - Duration seconds round-trip (`0.25 s` → `250 ms` → `"0.25 s"`, `5.0 s` → `5000 ms` → `"5.0 s"`).
    - All 13 Neon-only behaviors (dock mode emits 0 bottom-tab frames; validation chip reflects `show_validation_window`; export banner dismiss clears `export_status`; invalid variable rename populates error; eyedropper requests 1 screenshot across 5 idle frames and cancels on right-click; toolbar carets disabled in Master View; Table Inspector with no cell disables Delete row/col and shows no `"3 of 3"`; media delete toast includes count `"Deleted 1 file"` / `"Deleted 2 files"`; floating panel respects `min_width`).
- **Docs to update:** `docs/ui/shell-panels-dialogs.md`, `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Keep `updates.rs` (`apps/coursecraft`) desktop-gated cleanly; all `ui-egui` changes are wasm-safe.

---

### S13 `[LARGE]` — Web Editor IndexedDB Autosave & Crash Recovery

- **Scope:** Item **24b** (split from Item 24 per base plan)
- **`[LARGE]` Estimate & Smaller Alternative:**
  - **Effort / Risk:** **Large / High** (~1–2 days + manual browser QA across Chromium/Firefox/Safari including Private Browsing & quota limits). No IndexedDB helper crate exists in `Cargo.lock`, so implementation requires raw `web-sys` + `js-sys` + `wasm-bindgen` callback/Promise/Future plumbing across ~10 new `web-sys` features, plus debounced dirty-revision serialization (without freezing the single-threaded wasm UI on large media courses) and startup recovery UI interacting with `Welcome`, `WebUnsavedState`, and `beforeunload`.
  - **Smaller Alternative (if Lead drops S13 from M69):** Keep **24a** (the one-time download notice in **S10**) plus existing `beforeunload` warning (`wasm_app.rs:51-77`), OR store **JSON-only** (`course.json` text without binary media, capped at ~2 MiB) in `localStorage` as a lightweight text-draft fallback, deferring full `.ccraft` + media IndexedDB persistence to a dedicated web-storage milestone.
- **Files and functions (if kept):**
  - `apps/coursecraft/Cargo.toml:53`: add `web-sys` features `["IdbFactory", "IdbOpenDbRequest", "IdbDatabase", "IdbTransaction", "IdbTransactionMode", "IdbObjectStore", "IdbRequest", "IdbVersionChangeEvent", "DomException"]` (zero new crates; `web-sys 0.3.107` is already locked).
  - New `apps/coursecraft/src/web_autosave.rs` (storage trait + pure recovery state machine compiled on all targets for unit tests; `#[cfg(target_arch = "wasm32")]` IndexedDB backend).
  - `apps/coursecraft/src/wasm_app.rs` & `apps/coursecraft/src/web_state.rs` & `apps/coursecraft/src/main.rs`: debounced periodic save trigger (e.g., 30 s after last revision change, skipping while dragging or editing), startup draft check, `"Restore unsaved draft?"` modal (Esc/Discard/Restore, matching desktop `Restore autosave`), and clearing draft on Save/New/Open.
- **Exact change:**
  1. Define a single IndexedDB database `"coursecraft_autosave"` (v1), object store `"drafts"`, fixed key `"latest"` storing `{ version: 1, saved_at_ms, title, ccraft_bytes: Uint8Array }` (or `course_json` + separate media store to avoid re-zipping unchanged media blobs on every autosave!).
  2. Enforce a hard size cap (e.g., 64 MiB) and treat every IDB / quota / private-browsing error gracefully as a single non-fatal status warning — never panic or block editing.
  3. On startup, asynchronously probe `"latest"` via `wasm_bindgen_futures::spawn_local`; when a draft is found before the user opens/edits a course, present the Restore Draft modal (`Restore` loads via `coursecraft_format::open_project`, `Discard` deletes the key).
  4. Clear the draft upon successful `perform_web_save`, `New`, or `Open`.
- **Tests to add:**
  - Native unit tests in `apps/coursecraft/src/web_autosave.rs` against an in-memory mock `DraftStore` covering: dirty debounce, cap enforcement, quota failure graceful fallback, restore flow, discard flow, and clear-on-save/open/new.
  - `cargo xtask wasm` compilation verification.
- **Docs to update:** `docs/ui/shell-panels-dialogs.md` (note web Restore draft behavior), `CHANGELOG.md`.
- **Risk:** **High.** Single-threaded wasm UX impact during serialization of media-heavy courses and browser-specific IDB quirks require real browser testing.

---

### S14 — Non-Threaded Performance Wins (Ribbon Cache, Player A11y Cache, Effect Logging, Links, Compose, Preview & States)

- **Scope:** Items **44**, **45**, **46**, **47**, **48**, **49** (all non-threaded Group H items)
- **Files and functions:**
  - **Item 44 (`P4`):** `crates/ui-egui/src/ribbon/mod.rs` (`RibbonState:37-67`, `refresh_text_state:127-141`, `show:793`), `crates/ui-egui/src/text_format.rs` (`targets:153`, `state:532` → add `state_for_targets`), `crates/ui-egui/src/canvas/inline_edit.rs` (`InlineEdit:12-33`, bump `edit_generation: u64` on buffer/runs/paragraphs mutation).
  - **Item 45 (`P10`):** `apps/coursecraft-player/src/a11y.rs` (`AccessLayer::after_frame:284-346`, add pure `a11y_fingerprint` helper under `#[cfg(any(target_arch = "wasm32", test))]`), `apps/coursecraft-player/src/app.rs` (`Playing::sync_a11y:1123-1178`).
  - **Item 46 (`5.13`):** `apps/coursecraft-player/src/app.rs` (`Playing::handle_input:499-514, 532-537, 555-562`).
  - **Item 47 (`5.5`):** `crates/render/src/text_layout.rs` (`fill_item_links:2017-2155`).
  - **Item 48 (`5.14`):** `crates/render/src/compose.rs` (`resolve_state_overrides:1630-1710`, `compose_object_opts:1875-2058`).
  - **Item 49 (Residuals):** `crates/logic/src/lib.rs` (`PlayPlan::draw_seed(&self) -> u32`), `crates/ui-egui/src/preview.rs` (`Preview::handle:1011`, `Preview::layout_videos:1017-1024`), `crates/ui-egui/src/states.rs` (`paint_checkerboard:537-563`).
- **Exact change:**
  1. **Item 44 (`P4` — Cache `refresh_text_state`):**
     - Add `edit_generation: u64` to `InlineEdit` (incremented whenever `buffer`, `live_runs`, or `live_paragraphs` changes).
     - Add a `TextStateCacheKey` on `RibbonState` capturing ALL 8 dependencies: `(course_epoch, session.revision, story_view, editing_state, selection, inline_edit_key_with_generation, inline_edit_selection, pending_caret_style)`.
     - Skip `refresh_text_state` when the key matches (and when `ribbon.collapsed`, refreshing on demand if Command Search opens). On cache miss, compute `targets = text_format::targets(editor)` **once** and pass it to `text_format::state_for_targets(editor, &targets)` to eliminate the duplicate `targets()` walk.
  2. **Item 45 (`P10` — Cache web player a11y tree):**
     - Add a deterministic, allocation-free `a11y_fingerprint(player, frame, items, show_nav, show_menu) -> u64` (hashing `Player` slide/lightbox/epoch/layers/states/variables/answers/selections/marker/panel_offsets/whole-second timers/reviewing/visited/exited/paused/speed + `PlayerFrame` ended/awaiting_start/drawer/notice/chrome/focus/captions/volume/fullscreen + `items` count/hit/rect/text-hash/links/marks + `show_nav`/`show_menu`).
     - In `AccessLayer::after_frame` (`a11y.rs:305`), if `fingerprint == self.last_fingerprint` and `self.previous.is_some()`, skip `build_access_tree` completely; if only `transform != self.last_transform`, call `self.reconcile(prev_tree, transform)` directly using cached `self.previous`. Always run `sync_start_gate`, `html lang`, and `push_focus`.
  3. **Item 46 (`5.13` — Gate player effect serialisation):**
     - In `apps/coursecraft-player/src/app.rs:499-514`, gate `serde_json::to_string(effect)` and `push_log_entry` behind `if self.log_effects || self.show_log` (same guard for desktop `RunJavaScript` `:532` and `Print` `:555` log entries; console warning/behavior stays unchanged when `log_effects` is on).
  4. **Item 47 (`5.5` — Fast-path `fill_item_links`):**
     - Add `fn has_link(runs: &[ResolvedTextRun]) -> bool { runs.iter().any(|r| r.link.is_some()) }`.
     - In `text_layout.rs:2017-2155`, before computing text rects or calling `layout_text`, check `has_link` for `Visual::Text`, `Visual::Path`, `Visual::Shape`, and skip whole `Visual::Table`s (and individual table cells) whose runs have zero links (clearing `item.links`).
  5. **Item 48 (`5.14` — Single-pass hover/down state scan in compose):**
     - Fold `"hover"` and `"down"` state lookups into `resolve_state_overrides` (`compose.rs:1630-1710`) in a single scan over `object.states` (preserving exact first-match semantics on duplicate state names), returning raw `hover_fill: Option<&Color>`, `down_fill: Option<&Color>`, `down_has_fill_style: bool` on `StateOverrides`, and parse colors only for `ObjectKind::Button | ObjectKind::Shape`. Delete the 3 redundant scans at `:1893-1910`.
  6. **Item 49 (Preview & States residuals):**
     - `crates/logic/src/lib.rs`: add `pub const fn draw_seed(&self) -> u32` on `PlayPlan`.
     - `crates/ui-egui/src/preview.rs:1011`: rebuild `self.play_plan` only when `self.play_plan.as_ref().is_none_or(|p| p.draw_seed() != state.draw_seed)` (check `show()` too on `RetryQuiz`).
     - `crates/ui-egui/src/preview.rs:1017-1024` (`layout_videos`): `take()` `self.state` instead of `self.state.clone()`, build `Player` with `resume_with_plan`, call `self.media.layout_videos(&player, &self.view)`, and restore `self.state = Some(player.into_state())`.
     - `crates/ui-egui/src/states.rs:537-563` (`paint_checkerboard`): draw 1 solid background `rect_filled(rect, ..., a)` + 1 single `egui::Mesh` containing all `b`-colored cells (2 shapes instead of 240 `rect_filled` calls per thumbnail — zero texture churn, 100% deterministic in headless tests).
- **Tests to add (and existing tests to update):**
  - **Update** `apps/coursecraft-player/src/tests.rs:105-116` (`hello_course_start_emits_slide_entered`): construct `Playing::from_course(course, true)` (or set `show_log = true`) because `log` is intentionally empty when logging is off (reason: item 46).
  - **Add:**
    - `crates/ui-egui`: test that `refresh_text_state` does not recompute on idle frames and DOES recompute on each of the 8 dependency mutations (`course_epoch`, `revision`, `selection`, `inline_edit` typing, `inline_edit_selection`, `pending_caret_style`, `editing_state`, `story_view`).
    - `apps/coursecraft-player/src/a11y.rs`: unit tests for `a11y_fingerprint` (stable across idle ticks; changes on slide/layer/variable/timer-second/focus/drawer/notice/item-rect change).
    - `apps/coursecraft-player/src/tests.rs`: assert `playing.log.is_empty()` when `log_effects == false && show_log == false`.
    - `crates/render`: unit tests for `fill_item_links` skipping linkless text/shapes/tables while still locating links when present; single-pass `resolve_state_overrides` matching prior hover/down fill behavior including duplicate state names.
    - `crates/ui-egui`: `Preview::handle` reuses cached `play_plan` until `draw_seed` changes; `paint_checkerboard` emits `<= 2` painter shapes.
- **Docs to update:** `CHANGELOG.md`.
- **Risk:** **Low–Medium.** Main subtlety is ensuring `a11y_fingerprint` (Item 45) and `TextStateCacheKey` (Item 44) never miss a state change. 100% wasm-safe (L2/L3/L6/player).

---

### S15 `[LARGE]` — Desktop Ctrl+S Save Off UI Thread (`P1`) & Autosave Owner Marker (`P9`)

- **Scope:** Item **42** (`P1` Ctrl+S + `P9` autosave)
- **`[LARGE]` Estimate & Smaller Alternative:**
  - **Effort / Risk:** **Large / High** (`P1`: async save state machine, `SaveAs` rollback, `FolderRecord` transfer, `saved_revision` snapshotting, close-while-saving guard, double-save & concurrent file-op lock, `EditorHostAdapter::save`, persistent saving badge, desktop test updates; **`P9` true clone elimination:** requires per-slide Copy-on-Write `Arc<Slide>` across L1 `coursecraft-course` and L5 `coursecraft-engine` — a separate architectural refactor).
  - **Smaller Alternative (RECOMMENDED for M69):**
    1. Implement full async background worker for **`P1` (Ctrl+S / Save As)** covering `.ccraft`, `.ccraft-folder`, and `.json` (moves version snapshot, zip write, CRC verify, and retry sleeps off the UI thread).
    2. For **`P9`**, move `autosave::write_owner_marker(&auto_path)` (`desktop_app.rs:1081`) into the existing `"coursecraft-autosave"` worker thread, and **defer** `Course` CoW (`Arc<Slide>`) to a dedicated model/engine milestone (note `course.clone()` for JSON-only AST takes ~1–3 ms even on 100-slide courses because media bytes are already `Arc<[u8]>` zero-copy!).
- **Files and functions (desktop-only `#[cfg(not(target_arch = "wasm32"))]`, exempt app crate):**
  - `apps/coursecraft/src/main.rs`: `EditorApp` fields (`:144-205`), close interception (`:682-690`), unsaved-changes / conflict modal continuations (`:832-837, 883-894`).
  - `apps/coursecraft/src/desktop_app.rs`: `should_intercept_close` (`:63-69`), `perform_save` / `save_project_file` (`:598-685`), `perform_save_as_folder` (`:836-867`), `perform_save_as` (`:869-891`), `update_autosave` (`:1049-1113`), `is_blocked_file_request` (`:1175-1188`).
  - `apps/coursecraft/src/control_adapter.rs`: `EditorHostAdapter::save` (`:134-243`, wait or refuse with clear busy error while an interactive save is in flight).
  - `crates/ui-egui/src/ui_state.rs` & `crates/ui-egui/src/status.rs`: persistent `saving_in_progress: bool` indicator in the status bar (doesn't auto-expire after 5 s like `status_message`).
- **Exact change:**
  1. Add `ActiveSave` struct on `EditorApp` holding: `rx: mpsc::Receiver<SaveOutcome>`, `saved_revision: u64`, `target_path: PathBuf`, `rollback: Option<PreviousProjectMeta>` (for Save As failure), and `on_success: Option<PendingAction>` (for Close / Open / New / Quit continuations).
  2. In `save_project_file`, validate preconditions (`changed_on_disk` when `!overwrite`), bump `save_epoch` (canceling any in-flight autosave), snapshot `course.clone()`, `editor.used_media()` (`Arc<[u8]>`), `revision = editor.session.revision`, and optional `FolderRecord`, set `editor.ui.saving_in_progress = true`, and spawn `"coursecraft-save"` worker thread that executes `keep_version` + `save_to_arc` / `save_folder_to_arc` / `write_atomic` + `verify_ccraft_file`, sends `SaveOutcome`, and calls `ctx.request_repaint()`.
  3. Poll `active_save` every frame in `EditorApp::update`: on `Ok(outcome)`, update `project.{disk_stamp, folder}`, mark `saved_revision` clean **only if** `editor.session.revision == active.saved_revision` (preserving dirty flag if user edited mid-save!), clear `saving_in_progress`, emit `set_status(tl!("Saved"))`, and execute `active.on_success` if present; on `Err(e)`, restore `rollback`, call `set_error(e)`, and clear `saving_in_progress`.
  4. Prevent double save & concurrent file ops: extend `is_blocked_file_request` (`desktop_app.rs:1175-1188`) to block `Save`, `SaveAs`, `SaveAsFolder`, `Open`, `OpenFolder`, `OpenRecent`, `OpenExample`, `OpenTemplate`, `PickPptx`, `Quit`, dropped files, and `update_autosave` while `active_save.is_some()`. Extend `should_intercept_close` (`:63-69`) to cancel OS close while `active_save.is_some()` and set `active_save.on_success = Some(PendingAction::CloseRequested)` so the app exits cleanly right after the save finishes!
  5. Move `autosave::write_owner_marker(&auto_path)` (`desktop_app.rs:1081`) inside the `"coursecraft-autosave"` worker thread (`:1089`).
- **Tests to add (and existing tests to update):**
  - Update desktop tests in `apps/coursecraft/src/m27_files_ui_tests.rs` / `tests.rs` that call `perform_save()` and immediately assert disk output to call a `wait_for_save()` helper (mirroring `wait_for_autosave()` at `m27_files_ui_tests.rs:91-101`).
  - Add tests: double Ctrl+S while save is in flight is ignored; editing during an in-flight save keeps `dirty == true` after save completes; Save As failure rolls back `project.path`; close request during save waits for completion and then closes.
- **Docs to update:** `CHANGELOG.md`.
- **Risk:** **High.** Concurrency/lifecycle edge cases (window close mid-save, Save As rollback, edit-during-save dirty tracking, control adapter race). Desktop-only (`#[cfg(not(target_arch = "wasm32"))]`); wasm unaffected.

---

### S16 `[LARGE]` — Desktop Picture Decode Off UI Thread (`P2`)

- **Scope:** Item **43** (`P2`)
- **`[LARGE]` Estimate & Smaller Alternative:**
  - **Effort / Risk:** **Large / High** (L3 `coursecraft-render` is in `WASM_CRATES`, so all threading must live cleanly behind `#[cfg(not(target_arch = "wasm32"))]`; `offscreen.rs` MUST remain 100% synchronous for single-frame PNG/MP4/PDF/print export; tier upgrades must not flash back to placeholder; `MediaCache` reset on `replace_media_bytes` must shut down or detach prior workers cleanly; `guard_tests` and `thread_local! PICTURE_DECODES` need deterministic handling).
  - **Smaller Alternative (RECOMMENDED if Lead keeps S16):** Single persistent background worker thread per **opt-in** async `MediaCache` (`MediaCache::new_async()` used ONLY by desktop interactive `Editor` and `Playing`, keeping `MediaCache::new()` synchronous for `offscreen.rs`, wasm, and unit tests), handling **raster `decode_image_fitted` only** (leaving SVG/GIF/WebP animation synchronous), with bounded queue + in-flight `ContentKey` dedup.
- **Files and functions:**
  - `crates/render/src/media.rs`: `MediaCache` (`:408-430`), `MediaCache::new` / new `new_async`, `begin_frame` (`:519`), new `drain_decoded(&mut self, ctx: &egui::Context)`, `texture_with_key` (`:1446-1573`, specifically `:1490`), `test_counts::PICTURE_DECODES` (`:187-209`).
  - `crates/ui-egui/src/lib.rs`: `Editor::new` (opt into `MediaCache::new_async()` on desktop non-test or via flag), `replace_media_bytes` (`:1403`, preserve async mode instead of resetting to sync `MediaCache::new()`), call `media_cache.drain_decoded(ctx)` each frame.
  - `apps/coursecraft-player/src/app.rs`: opt into `MediaCache::new_async()` on desktop and call `drain_decoded(ctx)` each frame.
  - Verify `crates/render/src/offscreen.rs:730,764,809,830` continues using synchronous `MediaCache::new()`.
- **Exact change:**
  1. Add an internal `#[cfg(not(target_arch = "wasm32"))] struct DecodeWorker` owned by `Option<DecodeWorker>` on `MediaCache`:
     - Bounded/coalesced job channel (`mpsc::Sender<DecodeJob>` + `mpsc::Receiver<DecodeResult>`), `in_flight: HashSet<(String, ImageTier)>` dedup set, and clean shutdown on `Drop` (dropping `tx` lets the worker exit cleanly without leaking threads across tests).
     - Worker runs `coursecraft_media::decode_image_fitted(&job.bytes, job.max_dim, &job.limits)`, returns `DecodeResult { key, tier, content_key, decoded: Result<DecodedImage, String> }`, and calls `job.ctx.request_repaint()`.
  2. In `MediaCache::texture_with_key` (`:1446-1573`):
     - When `self.worker.is_none()` (wasm, `offscreen.rs`, sync tests): keep the exact existing synchronous decode path.
     - When `self.worker.is_some()` (desktop interactive hosts):
       - On fresh miss (no existing texture): insert `MediaEntry::Loading`, enqueue `DecodeJob` if not already in `in_flight`, and return `MediaView::Pending` (existing placeholders in `paint/mod.rs:1785,1866` and `paint/shapes.rs:1193` already render cleanly!).
       - On tier upgrade (`meta.tier < requested_tier` with an existing lower-tier `MediaEntry::Texture`): **keep returning the existing lower-tier `MediaView::Ready`** while enqueuing the higher-tier job in `in_flight` (no flicker back to placeholder!).
  3. In `drain_decoded(&mut self, ctx: &egui::Context)`: drain completed `DecodeResult`s via `try_recv()`, remove from `in_flight`, upload `ColorImage::from_rgba_unmultiplied` → `ctx.load_texture` on the UI thread, populate `shared_textures` + `entries` + `picture_meta`, and increment `test_counts::note_picture_decode()` on the UI thread (keeping `thread_local! PICTURE_DECODES` accurate!).
- **Tests to add (and existing tests to check):**
  - Keep `crates/render/src/media.rs:1867-1950` and `crates/ui-egui/src/guard_tests.rs:170-256` green (either using sync `MediaCache::new()` by default in unit tests or draining worker results cleanly).
  - Add desktop-only (`#[cfg(not(target_arch = "wasm32"))]`) tests in `crates/render/src/media.rs`:
    - Async `MediaCache::new_async()` returns `MediaView::Pending` immediately on first lookup, decodes on worker thread, and returns `MediaView::Ready` after `drain_decoded(ctx)` without blocking the caller.
    - Tier upgrade (`Thumbnail` → `Canvas`) keeps returning `MediaView::Ready` (never flashes `Pending`) while upgrading.
    - Corrupt image bytes transition cleanly to `MediaView::Failed` without panic.
    - Dropping `MediaCache` terminates the worker cleanly.
  - Verify `cargo xtask wasm` passes with zero thread code compiled on `wasm32`.
- **Docs to update:** `CHANGELOG.md`.
- **Risk:** **High.** Thread lifecycle, `offscreen.rs` regression risk if sync default is ever broken, and tier-upgrade race conditions.

---

### Optional Step S17 `[LARGE — Recommend Defer Out of M69]` — Clipped Web DOM Overlays (`N36(c)`)

*(Included for completeness if the Lead elects to keep `N36(c)` in M69; recommended to move out of scope per Section 2.)*

- **Scope:** Item **12c (`N36(c)`)**
- **`[LARGE]` Estimate & Smaller Alternative:**
  - **Effort / Risk:** **Medium–Large / Medium–High** — changes public `MediaBackend::layout_video` across 3 crates (`coursecraft-playback`, `coursecraft-render`, `apps/coursecraft-player`), introduces CSS `clip-path: inset(...)` + caption positioning edge cases when a scrolled video's bottom edge is clipped, updates `docs/spec/course-model.md:191`, and requires real browser QA on wasm.
  - **Smaller Alternative (RECOMMENDED):** Defer out of M69; keep the current documented hide-and-show-clipped-poster behavior (`docs/spec/course-model.md:191`).
- **Files and functions (if kept):**
  - `crates/render/src/compose.rs`: `overlay_screen_rect` (`:1283-1308`) → add `pub struct OverlayPlacement { pub rect: [f32; 4], pub clip_insets: [f32; 4] }` (`[top, right, bottom, left]` in screen px) and `pub fn overlay_screen_placement(transform, item) -> Option<OverlayPlacement>` (returns `None` only when `item.rect.intersect(clip)` is empty / non-positive).
  - `crates/playback/src/lib.rs`: extend `MediaBackend::layout_video` (`:1042`) or add `layout_video_clipped(&mut self, object: &str, placement: Option<([f32; 4], [f32; 4])>)` with default delegating to `layout_video`; in `WebBackend` (`:2558-2598`), set `clip-path: inset({t}px {r}px {b}px {l}px)` when any inset `> 0.0` (else `none`), and clamp/clip the sibling caption `<div>` (`:2570-2588`) inside the visible `[y + t .. y + h - b]` band.
  - `crates/render/src/media_driver.rs:589`: call `overlay_screen_placement` → `layout_video_clipped`.
  - `apps/coursecraft-player/src/web_object.rs:132, 176-190`: apply `clip-path: inset(...)` on the `<iframe>` element.
- **Tests & Docs (if kept):** Pure-Rust unit tests in `crates/render/src/neon_render_tests.rs` and `crates/playback/` for `overlay_screen_placement` (fully inside, partly clipped on each edge, wholly outside) and CSS `clip-path` formatting; update `docs/spec/course-model.md:191` and `CHANGELOG.md`.

---

## 6. Recommended Step Order & Decision Summary for the Lead

| Order | Step | Base Items | Risk | Tag |
|---|---|---|---|---|
| 1 | **S1** Palette contrast, `DESIGN.md`, `IconTone::Accent`, `m31-report.md` | 28, 29, 41 | Low | Routine |
| 2 | **S2** Save pruning, verify media refs, state `src` trim, control path confinement, audio error | 1, 2, 3, 4, 5 | Low–Med | Routine |
| 3 | **S3** Glossary Replace All & XLIFF whitespace/unit-id errors | 6, 7 | Low | Routine |
| 4 | **S4** Slide resize (`N4`–`N9`) & Slide Size dialog | 8 | Low–Med | Routine |
| 5 | **S5** State command checks, button state `runs`, preview subset bank draws | 9, 10, 11 | Low–Med | Routine |
| 6 | **S6** Runtime semantics (`N118(c)`, `N3`) & lightbox resume test | 12a, 12b, 16 | Medium | Routine (Spec first) |
| 7 | **S7** Web resume `visibilitychange`, LMS status override, LTI hardening | 13, 14, 15 | Low–Med | Routine |
| 8 | **S8** Accessibility (`L5`, `N114`, `N117(b)`, `N117(e)`) | 17, 18, 19, 20 | Medium | Routine |
| 9 | **S9** Localization (`tl!`), `"Colour"` spelling, pluralization, icons & Close footers | 21, 39 | Low | Routine |
| 10 | **S10** Menus, web shortcuts, web parity & notice, symbols, inline-edit Escape | 22, 23, 24a, 25, 26, 27 | Low–Med | Routine |
| 11 | **S11** UI/UX polish: buttons, cursors, hover fills, dock tabs, disabled/empty/selected | 30, 31, 32, 33, 35, 36, 38 | Low–Med | Routine |
| 12 | **S12** Inspector overflow, duration units (seconds), all 13 Neon-only fixes | 34, 37, 40 | Low–Med | Routine |
| 13 | **S13** Web IndexedDB autosave & draft recovery | 24b | High | **`[LARGE]`** |
| 14 | **S14** Non-threaded performance wins (`P4`, `P10`, `5.13`, `5.5`, `5.14`, residuals) | 44, 45, 46, 47, 48, 49 | Low–Med | Routine (Perf) |
| 15 | **S15** Desktop Ctrl+S save off UI thread (`P1`) + `P9` owner marker | 42 | High | **`[LARGE]`** |
| 16 | **S16** Desktop picture decode off UI thread (`P2`) | 43 | High | **`[LARGE]`** |
| *(opt)* | **S17** Clipped web DOM overlays (`N36(c)`) | 12c | Med–High | **`[LARGE]` Recommend Defer** |
