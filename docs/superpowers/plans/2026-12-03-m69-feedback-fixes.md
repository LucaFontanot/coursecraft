# M69 feedback fixes and text size unit — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix six owner-reported bugs and add a Points/Pixels text size unit preference.

**Architecture:** Each fix is local to one crate: web media backend (`coursecraft-playback`), the
effect painter and text layout (`coursecraft-render`), and the editor (`coursecraft-ui-egui`, plus
`apps/coursecraft` prefs). No course-model change, no new engine command.

**Tech Stack:** Rust, egui/epaint fork (rev 6d518fc), craft-ui docking, wasm-bindgen web audio.

**Spec:** `docs/superpowers/specs/2026-12-03-m69-feedback-fixes-design.md`

## Global Constraints

- AGENTS.md golden rules: no `unwrap`/`expect`/`panic!` in non-test code; input numbers are hostile; L0–L5 and the player stay wasm-clean.
- Every user-facing string through `tl!`; UI changes update `docs/ui/` tables and `feature-parity.md` counts in the same commit.
- Player behaviour changes are noted in `docs/spec/triggers.md`.
- `cargo xtask ci` passes before each commit; `CHANGELOG.md` gets an "Unreleased" line per user-visible fix.
- Commit per task, message prefixed `M69:`, ending with the Co-Authored-By line.

## Review Focus

- Same media file on two slides under the same id (an intended reuse): must still play once per slide entry, not twice.
- Blur 0 must look exactly like today (hard shadow), and Lite mode must stay within `max_effect_layers` copies.
- Points ↔ px round-trips: typing 12 pt then reading back shows 12, not 11.99 / 12.01; presets land on exact px (16 px for 12 pt).
- A seek click during playback on a slide with no media keeps working as today (wall clock path).
- Shortcuts in the main window with the timeline docked behave exactly as today (Space only when the timeline is the visible bottom tab).

---

### Task 1: Web audio never replays a finished or different file

**Files:**
- Modify: `crates/playback/src/lib.rs` (`WebBackend::play` ~2399-2432; desktop reuse paths ~1757-1774)
- Test: `crates/playback/src/lib.rs` tests module (non-wasm logic) — extract a pure helper so it is testable on desktop
- Modify: `docs/spec/triggers.md` (Media section), `CHANGELOG.md`

**Interfaces:**
- Produces: `fn reuse_track(track_src: &str, new_src: &str, ended: bool) -> bool` (pure, `pub(crate)`, compiled on all targets).

- [ ] **Step 1: Failing tests** `reuse_only_same_src_not_ended`: `reuse_track("a.mp3","a.mp3",false)` is true; `("a.mp3","b.mp3",false)` false; `("a.mp3","a.mp3",true)` false.
- [ ] **Step 2: Run** `cargo test -p coursecraft-playback reuse_only` → FAIL (not defined).
- [ ] **Step 3: Implement** `reuse_track`; store `src: String` on the web track struct; in `WebBackend::play`, when an existing track fails `reuse_track(&track.src, src, track.element.ended())`, call `self.stop(object)` and fall through to building a new track. Apply the same `src` check to the desktop backend's "still decoding" and "paused resume" reuse paths (a different `src` stops the old one and starts fresh).
- [ ] **Step 4: Run** `cargo test -p coursecraft-playback` and `cargo xtask wasm` → PASS.
- [ ] **Step 5: Spec + changelog**: Media section line "A media object id is unique per slide only: the player never reuses one slide's finished or different file for another slide's object with the same id." Changelog (Player): "A sound that finished on one slide no longer plays again on the next slides."
- [ ] **Step 6: Commit** `M69: web player never replays a finished sound under another slide's object`.

### Task 2: Shadow blur is a soft edge, not a spread

**Files:**
- Modify: `crates/render/src/paint/effects.rs` (`effect_copies`, `paint_shape_effect`, `paint_text_effect`)
- Modify: `docs/spec/course-model.md` (shadow wording ~316), `CHANGELOG.md`
- Test: `crates/render/src/tests.rs`

**Interfaces:**
- Produces: `effect_copies(offset, radius, glow, max_effect_layers, opacity) -> Vec<(f32,f32,f32,f32)>` (same signature; new distribution); `fn blur_offsets(radius: f32, count: usize) -> Vec<(f32, f32)>` for text.

- [ ] **Step 1: Failing tests**
  - `shadow_copies_reach_full_blur_outside`: for radius 10, max layers 6: max expansion ≥ 9.9, min ≤ −4.9 (shadow spans −r/2..+r), all alphas > 0, count ≤ 7.
  - `shadow_copies_zero_blur_unchanged`: radius 0 → exactly `[(dx,dy,0,strength)]`.
  - `rect_shadow_is_feathered`: render a 100×100 rect with shadow blur 20, offset 0 via `render_slide_rgba`; the pixel 15 px outside the edge has alpha strictly between the pixel 2 px outside and 0 (a ramp, not a band); with blur 0 the pixel 2 px outside is 0.
  - `text_shadow_honours_blur`: text shadow blur 0 vs 12 produce different pixel sums in a 10 px ring around the glyphs.
- [ ] **Step 2: Run** `cargo test -p coursecraft-render shadow_ text_shadow rect_shadow` → FAIL.
- [ ] **Step 3: Implement**
  - Rectangle silhouettes (rect and rounded rect, which covers pictures, tables, buttons): paint one `RectShape` with `with_blur_width(radius_px)` at the shadow offset, colour at `strength` alpha — no copies.
  - Other silhouettes: `effect_copies` spans −r/2..+r for shadows (glow keeps 0..r); copy alpha so the stacked middle reaches 90 % as today.
  - Text: `paint_text_effect` uses the expansion as a radius for `blur_offsets` (copies on a ring of that radius, evenly spaced, count = copies), so blur 0 stays one sharp copy.
- [ ] **Step 4: Run** `cargo test -p coursecraft-render` → PASS (existing pixel tests: if one encoded the old band, update it and say so in the commit).
- [ ] **Step 5: Docs** course-model shadow line: "`blur` softens the edge over about `blur` px; 0 is a hard shadow." Changelog (Editor and Player): "Shadow blur now softens the shadow's edge instead of making it bigger, on text too."
- [ ] **Step 6: Commit** `M69: shadow blur softens the edge (rects feathered, text blurred)`.

### Task 3: Bullets sit centred on the text

**Files:**
- Modify: `crates/render/src/text_layout.rs` (`VectorBullet`, marker layout ~1655-1695, `paint_marker` ~1313)
- Modify: `crates/render/src/paint/effects.rs:223` (shadow copies use `paint_marker` with the tint)
- Test: `crates/render/src/tests.rs`

**Interfaces:**
- Produces: `VectorBullet { ch, size, color, baseline_y: f32, text_size: f32 }` (screen px); `paint_marker(painter, marker, fallback)` unchanged signature.

- [ ] **Step 1: Failing test** `vector_bullet_centres_on_x_height`: lay out a bulleted paragraph (size 20, scale 1); compute the painted bullet's centre from the shapes (`paint_marker` into a recording painter, or expose `fn vector_bullet_centre(&LaidMarker) -> Pos2`); assert `|cy - (baseline - 0.27*20)| < 0.6`.
- [ ] **Step 2: Run** → FAIL (current centre ≈ 4 px higher).
- [ ] **Step 3: Implement** store `baseline_y` = paragraph first baseline (screen) and `text_size` = first run size × scale × shrink; `cy = baseline_y - 0.27 * text_size`; `paint_text_effect` draws markers through `paint_marker` with a tinted copy so shadows follow the vector bullet.
- [ ] **Step 4: Run** `cargo test -p coursecraft-render` → PASS.
- [ ] **Step 5: Commit** `M69: centre bullets on the text's x-height` (+ changelog line "Bullets line up with the middle of the text.").

### Task 4: Motion path point X/Y fields keep what you type

**Files:**
- Modify: `crates/ui-egui/src/properties/slide.rs:1190-1224`
- Test: `crates/ui-egui/src/fix_c_fields_tests.rs` (beside `motion_path_duration_keeps_typed_text_until_enter`)

**Interfaces:**
- Consumes: `grid_panel::committed_drag(ui, id, current, configure) -> (Response, Option<N>)`.

- [ ] **Step 1: Failing tests** `motion_path_point_x_commits_on_enter`: object with path `[(0,0),(200,0)]`; type `50` into point 1's X, press Enter → `update_motion_path` ran, `points[1].x == 50.0`. `motion_path_start_point_offsets_path`: set point 0's Y to `30` → `points[0] == (0,30)`.
- [ ] **Step 2: Run** `cargo test -p coursecraft-ui-egui motion_path_point` → FAIL.
- [ ] **Step 3: Implement** each coordinate with `committed_drag` and id `egui::Id::new(("mp_pt", &path.id, idx, axis))`; on a commit, copy `path.points`, set that coordinate, run `object.update_motion_path` once. Keep labels and layout of `show_paired_numeric_row` (two fields per row).
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `M69: motion path point fields commit typed and dragged values` (+ changelog).

### Task 5: Clicking the timeline during playback moves the playhead

**Files:**
- Modify: `crates/ui-egui/src/timeline_playback.rs` (`seek_to`, `flush_seeks`, `tick` ~820-880)
- Test: same file's tests (beside `seek_during_play_keeps_playing`)

**Interfaces:**
- Produces: private `seek_guard: Option<(u32 /*target*/, u64 /*mono at seek*/)>` on `TimelinePlayback`.

- [ ] **Step 1: Failing test** `seek_during_play_survives_tick_before_flush`: fake backend playing audio at 5000 ms; `seek_to(1000)`, then `tick` (no flush) → result in 1000..=1100; then `flush_seeks`, backend still reports 5000 for the next tick (lag) → result stays near 1000; once backend reports ~1050 → follows it.
- [ ] **Step 2: Run** → FAIL (returns ~5000).
- [ ] **Step 3: Implement** `seek_to` while playing sets `seek_guard`; `tick` ignores the media master clock while `seek_pending` or while the guard is set and the master is more than 300 ms from `target + elapsed`; the guard clears when they agree or after 1500 ms.
- [ ] **Step 4: Run** `cargo test -p coursecraft-ui-egui timeline_playback` → PASS (old `seek_during_play_keeps_playing` unchanged).
- [ ] **Step 5: Commit** `M69: seek during timeline playback moves the playhead` (+ changelog).

### Task 6: Shortcuts work from the floating timeline window

**Files:**
- Modify: `crates/ui-egui/src/lib.rs` (frame order ~3979-3980, Space condition ~1097-1103), `crates/ui-egui/src/dock.rs` (`record_timeline` ~738-749, timeline body ~625-654), `crates/ui-egui/src/shortcuts.rs:1113-1115`
- Test: `crates/ui-egui` dock tests

**Interfaces:**
- Produces: `fn timeline_visible(&self) -> bool` on `Editor` (docked as the active bottom tab, or floating).

- [ ] **Step 1: Failing tests** `forwarded_space_toggles_playback`: put a `Key::Space` press in `DockState::forwarded`, run a frame → playback toggled. `floating_timeline_space_works_with_other_bottom_tab`: timeline floating, `bottom_tab = Triggers` → Space toggles. `timeline_focus_from_its_own_body`: a click inside the timeline body sets `ui.timeline.focused`.
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** call `dock::replay_forwarded` at the very start of `Editor::show` (before `update_timeline_playback`); Space and C use `timeline_visible()` instead of `bottom_tab == Timeline`; the timeline body sets `focused` from its own `ui.input` pointer press inside its rect (and clears it on a press elsewhere in that viewport); remove the root-coordinate test in `record_timeline` for floating panels.
- [ ] **Step 4: Run** `cargo test -p coursecraft-ui-egui` → PASS.
- [ ] **Step 5: Commit** `M69: shortcuts work while the floating timeline has focus` (+ changelog).

### Task 7: Text size unit preference (Points / Pixels)

**Files:**
- Create: `crates/ui-egui/src/text_units.rs`
- Modify: `crates/ui-egui/src/preferences.rs` (`PrefsState.text_unit`, Interface section), `crates/ui-egui/src/requests.rs` (`EditorRequest::SetTextUnit(TextUnit)`), `crates/ui-egui/src/lib.rs` (`set_text_unit`), `apps/coursecraft/src/prefs.rs` (`Prefs.text_unit`, serde default `points`), `apps/coursecraft/src/desktop_app.rs` (load + save)
- Modify display sites: `ribbon/mod.rs` (`fmt_size` ~1700, size menu ~1853, spacing menu ~1863), `text_format.rs` (`SIZES`, `step_size`, `SPACINGS`), `properties/shape_text.rs` (Font size ~1941, Spacing ~1974), `properties/mod.rs` (multi Size ~3967), `properties/inputs.rs` (timer Size ~650)
- Docs: `docs/ui/ribbon.md` (Font size row), `docs/ui/panels.md` or preferences doc, `docs/ui/feature-parity.md`, `docs/spec/course-model.md` (size and letter spacing are slide px), `docs/formats/story/knowledge-roadmap.md:87`, `CHANGELOG.md`

**Interfaces:**
- Produces: `pub enum TextUnit { #[default] Points, Pixels }` (serde kebab-case), `TextUnit::to_display(self, px: f32) -> f32`, `TextUnit::from_display(self, v: f32) -> f32`, `TextUnit::suffix(self) -> String` (`tl!(" pt")`/`tl!(" px")`), `TextUnit::presets(self) -> Vec<f32>` (model px values of the 8–96 list in the chosen unit).

- [ ] **Step 1: Failing tests** `points_round_trip`: `Points.to_display(16.0) == 12.0`, `Points.from_display(12.0) == 16.0`; `to_display` rounds to 0.1 (`26.6667 → 20.0`); `Pixels` is identity; `points_presets_are_point_values`: first preset px = 8×4/3. UI test `font_size_field_shows_points`: text at size 26.6667 px shows "20 pt" in the inspector; typing 24 stores 32 px. `prefs_text_unit_defaults_to_points`: old `prefs.json` without the field loads as Points.
- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement** the module; thread `editor.ui.prefs.text_unit` into every listed site (display value and suffix through `to_display`/`suffix`, commits through `from_display`; Grow/Shrink step through `presets`); Preferences ▸ Interface gets a "Text size unit" combo (Points, Pixels) sending `SetTextUnit`; desktop app persists it.
- [ ] **Step 4: Run** `cargo test -p coursecraft-ui-egui -p coursecraft` → PASS.
- [ ] **Step 5: Docs + changelog** ("Font sizes are shown in points, like Storyline and PowerPoint; switch to pixels in Preferences.").
- [ ] **Step 6: Commit** `M69: text size unit preference (points by default)`.

### Task 8: Gate and report

- [ ] `cargo xtask ci`, `cargo xtask build-player`; then `docs/roadmap.md` M69 entry (done list, link to this plan).
- [ ] Commit `M69: roadmap`.
