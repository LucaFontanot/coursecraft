# M55b Plan Review (Gemini 4 Neon)

## Verdicts

- **Part 1 (B-07, SCORM manifest file paths):** **OK with changes**
- **Part 2 (B-42, web object iframe sandbox):** **OK with changes**
- **Part 3 (B-39, five runtime edge cases):** **OK with changes**
  - **3.1 Exited groups:** **OK with changes**
  - **3.2 Fade-in and intersections:** **OK**
  - **3.3 When intersections are checked:** **OK with changes**
  - **3.4 Layer hide cleanup:** **OK with changes**
  - **3.5 Keyboard links:** **Wrong** (scope contradicts `triggers.md` `ST-13` and breaks focus rings unless narrowed or paired with `coursecraft-render`)

---

## Part 1: B-07, SCORM manifest file paths

### 1. Is the problem real?
**Yes.** In `crates/scorm/src/lib.rs`, both `manifest_scorm12` (lines 186, 212, 215) and `manifest_scorm2004` (lines 234, 256, 259) pass `spec.launch` and every `<file href>` entry through `xml_escape` only. Spaces, `#`, `%`, `?`, `[`, `]`, and non-ASCII UTF-8 bytes are written unencoded into `href`.

### 2. Is the fix correct and complete? What would break?
- **SCORM manifests:** RFC 3986 segment encoding (keep `A–Z a–z 0–9 - . _ ~` and `/`, percent-encode all other UTF-8 bytes as `%XX` uppercase) is right. Because the output is pure ASCII `[A-Za-z0-9._~/%-]`, `xml_escape` afterwards is a harmless no-op. Existing example courses (`examples/*`) and test fixtures use only unreserved ASCII characters and `/`, so their manifests stay byte-identical.
- **xAPI / cmi5 packages:** Unaffected. `cmi5_xml` (`crates/xapi/src/package.rs:96`) and `tincan_xml` (`crates/xapi/src/package.rs:124`) hardcode literal `index.html` and do not emit `<file>` elements.
- **Readers that break without updates:** `validate_scorm_file_list` in `crates/strict-lms/src/manifest.rs:599-639` compares raw `<file href>` strings against literal `package_files`. Without percent-decoding in `strict-lms`, every encoded path triggers both `MANIFEST-MISSING-FILE` and `MANIFEST-UNLISTED-FILE`.
- **Other callers:** `xtask` (`xtask/src/main.rs`, `mock_lrs.rs`) does not parse `imsmanifest.xml` directly; `prove` and Autopilot (`crates/engine/src/autopilot.rs:713`) test LMS runtime calls, not `imsmanifest.xml`; `coursecraft-cli manifest` (`apps/coursecraft-cli/src/lib.rs:1438`) delegates to `manifest_scorm12`. Wasm stays working (pure Rust, zero new deps).
- **Out-of-scope note:** The web player still constructs unencoded URLs in `apps/coursecraft-player/src/media.rs:490` (`format!("media/{next_src}")`), `apps/coursecraft-player/src/web_object.rs:66`, and `crates/logic/src/run.rs:856`. Leave those out of M55b to keep scope tight, but note that `#` or `%` in media names will still break browser fetches until handled separately.

### 3. Missing, wrong, or risky items — concrete corrections
- **`strict-lms` must validate, not just decode:** If `validate_scorm_file_list` (`crates/strict-lms/src/manifest.rs:599`) blindly percent-decodes `href`, an unencoded `"media/my video.mp4"` would still pass the strict checker. Reject unencoded URI-unsafe bytes in `<resource href>` and `<file href>` (check RFC 3986 path-segment characters), and reject malformed `%` escapes (incomplete `%`, non-hex `%ZZ`, invalid UTF-8 bytes) with a manifest violation instead of ignoring them.
- **Check decoded traversal and self-listing in `strict-lms`:**
  - In `validate_scorm_file_list` (`manifest.rs:610`), run the `"imsmanifest.xml"` self-listing check on the decoded path so `%69msmanifest.xml` cannot slip past.
  - In `validate_scorm_orgs_and_resources` (`manifest.rs:588-595`), also decode `resource/@href` and verify no segment decodes to `..`, empty, or contains `/` (`%2F`), and keep `validate_scorm_manifest(xml, None)` checking `<file href>` URI syntax even when `package_files` is `None`.

### 4. Step split and test list
**Sensible** as 1 step. Add one negative `strict-lms` test asserting an unencoded space or broken `%ZZ` in `<file href>` is flagged as a violation, plus a test for an encoded launch `href`.

---

## Part 2: B-42, web object iframe sandbox

### 1. Is the problem real?
**Yes.** `create_frame` in `apps/coursecraft-player/src/web_object.rs:162-165` sets `sandbox="allow-scripts allow-same-origin allow-forms allow-popups"` on every iframe, including `WebSource::Folder` loaded from same-origin `media/{path}/{entry}` (line 66).

### 2. Is the fix correct and complete? What would break?
- **Model & exhaustive matches:** `ObjectKind::Web { source: WebSource }` (`crates/course/src/model.rs:2802`) is matched/constructed without `..` in ~16 places (`crates/course/src/validate.rs:3362`, `crates/course/src/media.rs:320`, `crates/render/src/compose.rs:2065`, `crates/engine/src/commands/object.rs:2347`, `crates/ui-egui/src/properties.rs:1047, 3245, 11279`, `crates/ui-egui/src/web_insert.rs:37`, `apps/coursecraft-player/src/web_object.rs:62`, plus tests in `course`, `engine`, `publish`, `cli`). All must compile with the new field.
- **Engine command tests that WILL break if missed:** Adding a new mutating command (e.g. `object.set_web_trusted`) to `REGISTRY` (`crates/engine/src/commands/mod.rs`) is strictly enforced by three existing test suites:
  1. `apps/coursecraft-cli/src/tests.rs:1208` requires every `REGISTRY` command to appear in `docs/cli.md`.
  2. `crates/engine/src/m27_all_commands_undo_tests.rs:1743, 1852, 2095` requires every `mutates: true` command in `command_cases()` (undo, differential, and scoped validation parity).
  3. `crates/engine/src/tests.rs:12694` asserts exact metadata (`mutates`, `UndoScope`, `slide_validation`) for every `REGISTRY` command.
- **MCP:** `apps/coursecraft-mcp/src/tools.rs:18-37` dispatches generically via `command_list`/`command_run`, so adding the command to `REGISTRY` exposes it to MCP automatically.
- **Validation tests that WOULD break if the publish note goes in `Course::validate` / `logic_guard`:** `Severity` (`crates/course/src/validate.rs:20-23`) only has `Error` and `Warning` (no `Info`). `examples/reference-course/course.json` contains a `WebSource::Folder` object (`media/web/mini/index.html`). Emitting `Severity::Warning` for untrusted folder web objects will break tests expecting zero warnings on valid courses and inflate warning counts in the editor status bar and Publish dialog (`crates/ui-egui/src/publish.rs:432-468`).
- **Other hosts & standards:** Editor preview, desktop player, offscreen renders, `prove`, Autopilot, and xAPI/cmi5 manifests draw placeholders or ignore iframe attributes (`docs/spec/course-model.md:180`), so they are unaffected. Wasm player rebuild is required so embedded Publish → Open in browser picks up the change.

### 3. Missing, wrong, or risky items — concrete corrections
- **Clarify `trusted` semantics on source changes:** Put `trusted: bool` on `ObjectKind::Web { source, #[serde(default, skip_serializing_if = "is_false")] trusted: bool }` (as planned), and in `object_set_web_source` (`crates/engine/src/commands/object.rs:2335`) reset `trusted = false` whenever switching to `WebSource::Url` or changing `Folder.path` (keep `trusted` only if `Folder.path` is unchanged and only `entry` changes). Otherwise trusting folder A silently trusts a newly swapped folder B, or leaves `"trusted": true` serialized on a URL web object. Reject `object.set_web_trusted` on `Url` sources (on single-object calls) or treat it as a no-op with clear error.
- **Put the pure sandbox helper where native `cargo test` runs:** In `apps/coursecraft-player/src/main.rs:32-33`, `mod web_object;` is gated behind `#[cfg(target_arch = "wasm32")]`. Native `cargo test` will never compile or run tests placed inside `web_object.rs`. Put `web_object_sandbox(source: &WebSource, trusted: bool) -> &'static str` either in `apps/coursecraft-player/src/main.rs` gated `#[cfg(any(target_arch = "wasm32", test))]` (matching `web_object_key` at line 27) or in `crates/course`.
- **Track `trusted` in `WebFrame`:** `WebFrame` (`apps/coursecraft-player/src/web_object.rs:15-18`) caches only `source: String`, and `needs_frame` (line 112) checks only `frame.source != src`. Store `sandbox: &'static str` (or `trusted: bool`) in `WebFrame` and recreate the iframe if it changes.
- **Editor UI location and guard:** There is **no** Web Tools contextual tab in `docs/ui/contextual-tabs.md:21-30`. Place the checkbox in the Inspector (`crates/ui-egui/src/properties.rs:11279-11336`). Gate it on `matches!(source, WebSource::Folder { .. })` — **not** `!props.web_is_url`, because clicking the "Folder" toggle sets `props.web_is_url = false` before `source` is committed as a `Folder`. Pass all new labels/tooltips through `tl!`. No `docs/ui/contextual-tabs.md` change is needed; update `docs/cli.md` (missing from the plan!) and `docs/ui/feature-parity.md` if the Web object notes column should mention it.
- **Where the publish note belongs:** Render the informational line directly in the Publish dialog (`crates/ui-egui/src/publish.rs`, around lines 400-515, alongside the existing informational `"Web packages do not report completion to an LMS."` note), scanning `MediaScope::Publishable` (scenes, masters, banks) for untrusted folder web objects. Do **not** add it to `Course::validate`, `logic_guard.rs`, or WCAG `audit.rs`.
- **Docs:** Also update `docs/spec/course-model.md:79, 173-181` (field table, JSON example, and sandbox sentence) and `docs/cli.md:342, 517`. (`docs/spec/triggers.md:154` only describes layering; add one short sentence there on the sandbox default and `trusted`.)

### 4. Step split and test list
**Sensible** (2 steps: model + command + player; editor UI + publish note + docs). Add to the test list:
- `object.set_web_source` switching from a trusted folder to a URL or a different folder clears `trusted`.
- `m27_all_commands_undo_tests.rs`, `crates/engine/src/tests.rs:12694`, and `docs/cli.md` sync test pass.
- Publish dialog test confirming the note appears for an untrusted folder web object and disappears once `trusted: true`.

---

## Part 3: B-39, five runtime edge cases

### 3.1 Exited groups (`sample_object` + `group_finished_exit`)

#### 1. Is the problem real?
**Partly / Yes.** `Player::sample_object` (`crates/logic/src/lib.rs:2227-2280`) never checks `group_finished_exit` (`crates/logic/src/run.rs:122-137`). Because of this, `object_current_bounds` (`lib.rs:2474`), `dropped_target` (`lib.rs:2500`), drag-target hit-testing in `object_dropped` (`run.rs:4914`), `hotspot_clicked` (`run.rs:4627`), and `check_intersections` (`run.rs:2310`) still treat members of an exited group as present.
However, `Player::object_is_live` (`run.rs:3154, 3176`) **already** checks `group_finished_exit`, so clicks (`click_check`), hovers, and dragging the member itself (`object_dropped` line 4887) already reject exited group members.

#### 2. Is the fix correct and complete? What would break?
- Applying `group_finished_exit` in `Player::sample_object` (before returning `Some(...)`) fixes `sample_object`, `sample_object_parts` (calls `sample_object` at line 2420), `object_current_bounds`, `dropped_target`, `object_dropped` target checks, `hotspot_clicked`, and `check_intersections`.
- Existing tests (`crates/logic/src/bughunt_r2_motion.rs:355-408` uses emphasis only, no exit) do not break. `compose.rs` already hides exited groups via `sample_group` (`compose.rs:3245`). Wasm, editor preview, `prove`, and Autopilot stay safe.

#### 3. Missing, wrong, or risky items — concrete corrections
- `sample_master_object` (`crates/logic/src/lib.rs:2359`) has the same omission for master groups (`master.group_of_object(&obj.id)`). Check it too for consistency.
- Expose `group_finished_exit` as `pub(crate)` in `run.rs` (or move to `lib.rs` — wait: M55a forbids moving code unnecessarily, so making `pub(crate) fn group_finished_exit` in `run.rs` and calling it from `lib.rs` is the smallest safe change).

#### 4. Step split and test list
**Needs test fix.** The plan's test ("a click/drop on a member does nothing") is weak: a click on an exited group member **already passes today** because `click_check` calls `object_is_live`. Write regression tests that fail without the fix:
- `player.sample_object(member)` returns `None` after the group's exit finishes.
- Dropping a draggable object onto an exited group member as a **drag target** (`Input::ObjectDropped`) misses.
- Clicking a hotspot image inside an exited group (`Input::HotspotClicked`) warns and places no marker.
- `objects_stop_intersecting` fires when a group's exit completes.

---

### 3.2 Fade-in and intersections (`object_current_bounds` opacity check)

#### 1. Is the problem real?
**Yes.** `Player::object_current_bounds` (`crates/logic/src/lib.rs:2481-2483`) returns `None` when `sample.opacity <= 0.0`. A fading-in object at `t = 0` has `opacity == 0.0`, so `enter_slide` -> `check_intersections` (`run.rs:2267`) misses the initial `objects_intersect`, disagreeing with `docs/spec/triggers.md:258-259`.

#### 2. Is the fix correct and complete? What would break?
- **Correct and complete.** Removing only `if sample.opacity <= 0.0 { return None; }` keeps every true-hidden guard intact: `object_state == Some("hidden")` (`lib.rs:2477`, which also resolves interactive group hidden state via `lib.rs:1940-1948`), hidden layer / `base_objects_hidden()` / outside timing window / finished exit / exited group (via `sample_object` at line 2480).
- No existing test in `crates/logic` or `crates/render` asserts `object_current_bounds == None` for `opacity == 0.0`. `dropped_target` (`lib.rs:2511`), `object_dropped` (`run.rs:4914`), and `focus.rs:2671` (`drop_position`) also call `object_current_bounds`, which makes fading-in targets consistently droppable as well.

#### 3. Missing, wrong, or risky items — concrete corrections
- None. Note `triggers.md:259` already matches this behavior; no spec change needed.

#### 4. Step split and test list
**Sensible.** The proposed tests (overlapping pair with fade-in entrance fires `objects_intersect` once at slide start; `hidden` object and object not yet in its timing window do not) are right.

---

### 3.3 When intersections are checked (`DragDropped`, `hide_when_timeline_ends`, `seek`)

#### 1. Is the problem real?
**Partly stale on `DragDropped`, yes on `hide_when_timeline_ends` and `seek`.**
- **`Input::DragDropped`:** The plan says `Input::DragDropped` returns early before `check_intersections`. In current code (`crates/logic/src/run.rs:676-694`), it does **not** return early — it falls through to `self.process(&mut q, out, trace)`. On a target hit, `drag_dropped` pushes `Event::DroppedOn` (`run.rs:4797`), so `process` runs `check_intersections` at line 986. **However**, on a miss or `return_if_wrong` (`run.rs:4718, 4722`), `send_home` (`run.rs:4806-4815`) moves the item back without pushing any event unless the item had a `drop_correct`/`drop_incorrect` state. In that case `q` is empty, `process` does 0 iterations, and `check_intersections` **never runs**.
- **`hide_when_timeline_ends`:** **Yes.** In `process` (`run.rs:985-1007`), `self.check_intersections(q)` runs at line 986 **before** `self.hide_layer(&layer, out)` at line 1006, and is never called again after hiding.
- **`seek`:** **Yes.** `seek_base` (`run.rs:4165-4216`) and `seek_layer` (`run.rs:4218-4292`) call `self.process(q, out, trace)`. When a forward or backward seek crosses an object's timing window without crossing a trigger event, `q` is empty and `check_intersections` never runs.

#### 2. Is the fix correct and complete? What would break?
- Calling `self.check_intersections(q)` at the end of `drag_dropped` (including after `send_home` returns) matches `object_dropped` (`run.rs:4976`) and ensures both hits and misses recompute intersections.
- Calling `self.check_intersections(q)` right after `self.hide_layer(&layer, out)` inside `process` (`run.rs:1006`) works cleanly because `process` is already inside `while let Some(fired) = q.pop_front()` and will immediately process any queued intersection events.
- Calling `self.check_intersections(q)` inside `seek_base` (before `self.process` at line 4211) and `seek_layer` (before `self.process` at line 4284, after updating `self.st.layer_clocks`) ensures intersections run and any resulting jump/exit aborts `seek_media` cleanly.
- No existing tests should break. Check `hide_when_timeline_ends_fires_triggers_first_then_hides_once` (`crates/logic/src/tests.rs:5434`): `TimelineEnds` still fires before `hide_layer`, and intersection triggers from the hide run right after.

#### 3. Missing, wrong, or risky items — concrete corrections
- Update `docs/spec/triggers.md:257` to add **timeline seek** to the list of moments when intersection frames are recomputed (currently it lists clock tick, motion-path move, state change, layer show or hide, and drag drop, but omits seek).
- In `drag_dropped` (`run.rs:4718, 4722`), do not forget the two early-return `send_home` branches! Put `self.check_intersections(q)` inside `send_home` (or right before those two `return`s) as well as at the end of `drag_dropped`.

#### 4. Step split and test list
**Needs test additions.** The plan says "Tests for drop and layer-hide", omitting a **seek** test. Add three regression tests that fail before the fix:
1. `DragDropped` miss / `return_if_wrong` (item with no drop states sent home) fires `objects_stop_intersecting` / `objects_intersect`.
2. Layer with `hide_when_timeline_ends: true` fires `objects_stop_intersecting` (or `objects_intersect` on uncovered base objects when `hide_base_objects: true`) on the tick the layer hides.
3. Backward/forward `Input::PlayerSeek` across an object's timing boundary fires `objects_intersect` / `objects_stop_intersecting`.

---

### 3.4 Layer hide cleanup (`try_again_layer` choices + `marker_open`)

#### 1. Is the problem real?
**Yes — both bugs are real, and `marker_open` has additional uncovered hide paths.**
- `show_layer` with `hide_other_layers: true` (`crates/logic/src/run.rs:2450-2457`) removes other visible layers inline without running the `try_again_layer` choice/drop/state cleanup from `hide_layer` (`run.rs:2526-2559`).
- Neither `hide_layer` (`run.rs:2514`), `show_layer` (`run.rs:2450, 2494`), `set_state` (`run.rs:2563`), nor `tick`/`seek` clears `self.st.marker_open` when the open marker's layer hides, gets covered by `hide_base_objects`, becomes `hidden`/`disabled`, or exits its timing window.
- Because `crates/render/src/focus.rs:1546` checks `if player.marker_open().is_some() && consume(ui, Key::Escape)`, a stale `marker_open` permanently hijacks Escape in the renderer (blocking `escape` key triggers and editor preview close).

#### 2. Is the fix correct and complete? What would break?
- Factoring the `try_again_layer` cleanup in `hide_layer` into a helper and calling it in `show_layer`'s `hide_other_layers` loop is clean and safe (`!self.question_locked_on_slide(slide)` protects locked questions when showing `correct_layer`/`incorrect_layer`).
- Clearing `marker_open` only in `hide_layer` and `show_layer`'s `hide_other_layers` is **incomplete** if a marker hides another way (see below).

#### 3. Missing, wrong, or risky items — concrete corrections
- **Cover all ways an open marker stops being visible/usable:** Add one small helper (e.g. `clear_stale_marker(&mut self, ...)`) that checks `self.st.marker_open`: if the open marker is no longer live (`!self.object_is_live(&open)`) or its state is `"disabled"`, clear it. Call it from:
  1. `hide_layer` (`run.rs:2514`)
  2. `show_layer` (`run.rs:2450` for `hide_other_layers`, and after line 2494 for `hide_base_objects: true` hiding a base marker!)
  3. `set_state` (`run.rs:2563` when hiding/disabling the marker or its interactive group)
  4. `tick` (`run.rs:3753`) and `seek_base`/`seek_layer` (`run.rs:4165, 4218`) when a marker leaves its timing window or finishes exit.
- **Decide and specify silent clear vs `Effect::MarkerClosed` + `Event::MarkerClosed`:** The plan does not say whether hiding a marker/layer merely sets `self.st.marker_open = None` (like slide entry at `run.rs:2118` and lightbox open at `run.rs:3029`), emits `Effect::MarkerClosed`, or also queues `Event::MarkerClosed` (`hide_layer` does not currently take `q: &mut Queue`). Decide upfront (silent clear or `Effect::MarkerClosed` without re-entrant triggers is safest; if `Event::MarkerClosed` is desired, pass `q` to `hide_layer`) and document the exact rule in `docs/spec/triggers.md:295-297`.
- **Also check `try_again_layer` + `show_layer` order:** In `show_layer` (`run.rs:2450-2457`), run `clear_try_again_if_needed` for each hidden `other` layer before pushing `Effect::LayerShown` for the new layer, matching `hide_layer`.

#### 4. Step split and test list
**Needs test fix.** In `crates/logic`, `Input::KeyPressed { key: "escape" }` (`run.rs:539-561`) does **not** check `marker_open` — only `crates/render/src/focus.rs:1546` does. A `crates/logic`-only test sending `Input::KeyPressed("escape")` would already pass before the fix!
- In `crates/logic`, assert `player.marker_open() == None` after: (a) hiding the marker's layer, (b) showing another layer with `hide_other_layers: true` or `hide_base_objects: true`, and (c) changing the marker's state to `hidden`.
- Add a `crates/render` focus test (or assert `player.marker_open().is_none()`) confirming Escape is no longer consumed after the marker's layer hides.
- Keep the `try_again_layer` reset test when another layer with `hide_other_layers: true` replaces it.

---

### 3.5 Keyboard links (`Player::object_links` / `Player::link_objects`)

#### 1. Is the problem real?
**Partly — real for active state overrides and `Path`, but wrong/contradictory for `StateExtra`, `Marker`, and `Table` in `crates/logic` alone.**
- `object_links` (`crates/logic/src/run.rs:149-168`) and `Player::link_objects` (`run.rs:3267-3295`) only inspect base `ObjectKind::Text { runs }` and `ObjectKind::Shape { text: Some(text) }`.
- They **do** miss:
  1. Active runtime state overrides (`StateDef.runs` and `StateDef.text` clearing base runs, `docs/spec/triggers.md:100`, `crates/render/src/compose.rs:1519-1571`).
  2. `ObjectKind::Path { path }` (`path.text.runs`), which `crates/render/src/text_layout.rs:2057-2070` **already** lays out into `item.links`!

#### 2. Is the fix correct and complete? What would break?
**The proposed fix as written is WRONG and breaks both the spec and the renderer UI:**
1. **`StateExtra` contradicts `docs/spec/triggers.md:107` (`ST-13`):** The spec explicitly states: *"State extras never create standalone accessibility nodes or keyboard focus stops (`ST-13`)."* Adding `StateExtra` links to `object_links` creates both `FocusTarget::Link` stops (`crates/render/src/focus.rs:482`) and standalone `AccessRole::Link` nodes (`crates/render/src/access.rs:2301`). Worse, `focus.rs:2584` explicitly skips `item.is_state_extra`, so any `StateExtra` link would have **no focus ring**.
2. **`Marker` links violate `triggers.md:299` and expose hidden links:** `triggers.md:299` says *"The card is not a hit target; the dot remains the marker's target."* Even worse, exposing `ObjectKind::Marker.runs` unconditionally would put links from **closed** markers into Tab order and screen readers! And `text_layout.rs:2099` produces empty `item.links` for `Visual::Marker`, so even open markers draw **no focus ring**.
3. **`Table` links produce invisible focus stops and unclickable links unless `coursecraft-render` is also updated:** `crates/render/src/text_layout.rs:2035-2101` only populates `item.links` for `Visual::Text`, `Visual::Path`, and `Visual::Shape` (`_ => {}` at line 2099). If `Player::object_links` adds `ObjectKind::Table` cell links without laying them out in `text_layout.rs`, `focus.rs:2587` (`link_group_rect`) returns `None` — Tab lands on an invisible focus stop with no focus ring (WCAG 2.4.7 failure), mouse clicks do nothing, and `access.rs:2324` falls back to the entire table's rect for every cell link.

#### 3. Missing, wrong, or risky items — concrete corrections
- **Do NOT include `StateExtra` links** (keep `ST-13`, `docs/spec/triggers.md:107`).
- **Do NOT include `Marker` links** unless the spec (`triggers.md:299`) is intentionally changed to make open marker cards interactive hit targets, gated on `self.st.marker_open.as_deref() == Some(&obj.id)`, AND laid out in `text_layout.rs`.
- **Resolve active runtime state in both `Player::object_links` (`run.rs:3299`) AND `Player::link_objects` (`run.rs:3267`):** Right now `link_objects` calls the stateless free function `object_links(obj)` (line 3279). Both must resolve `self.object_state(&obj.id)` matching `compose.rs:1519-1571` and `triggers.md:100`:
  - Active state `runs: Some(r)` with `!r.is_empty()` replaces base runs.
  - Active state `runs: Some([])` OR (`runs: None` and `text: Some(_)`) **clears** base runs (so links on the base text disappear in that state!).
  - On `ObjectKind::Shape` with `shape_allows_text(shape)` and base `text: None`, a non-empty `state.runs` still produces links (matching `compose.rs:1569`).
  - Include `ObjectKind::Path { path }` (when `path.text.is_some()`, with the same state override rule as `compose.rs:1146-1156`).
- **Decision needed on `Table` links:** Either:
  - **Option A (smallest safe M55b change, `crates/logic` only):** Scope 3.5 to active state overrides (`StateDef.runs`/`StateDef.text`) + `ObjectKind::Path` (exact parity with `text_layout.rs:2035-2101`), and defer `Table` links to a small follow-up that also adds `Visual::Table` link layout in `crates/render/src/text_layout.rs` (skipping cells covered by `row_span`/`col_span`).
  - **Option B (include `Table` now):** Add `ObjectKind::Table` (skipping merged/covered cells) in `crates/logic` **and** populate `item.links` for `Visual::Table` in `crates/render/src/text_layout.rs` in the same step so focus rings, screen-reader rects, and pointer clicks all work.

#### 4. Step split and test list
- Keep 3.5 as its own step, narrowed per Option A (or expanded into `text_layout.rs` per Option B).
- Add tests for:
  1. Active state with `StateDef.runs` exposes the state's links via `object_links` / `link_objects` and Tab focus (`crates/render::focus`).
  2. Active state with plain `StateDef.text: Some("plain")` (no `runs`) **removes** the base object's links.
  3. Link inside `ObjectKind::Path` is reachable via `link_objects` and Tab.
  4. `StateExtra` with a linked run does **not** add a focus stop or standalone `AccessNode` (`ST-13`).
  5. Only test `Table` cell links if Option B is chosen (and assert non-`None` `link_group_rect` so focus ring visibility is verified).

---

## Overall step split assessment

The 7–8 step split is sensible, with two minor adjustments:
1. Keep **3.2** and **3.3** as separate steps (or keep commits/tests cleanly distinct) because 3.2 is a 3-line pure deletion in `lib.rs` while 3.3 touches `drag_dropped`/`send_home`, `process`, `seek_base`/`seek_layer`, and `docs/spec/triggers.md`.
2. Add the missing checklist items to **Part 2 Step 1**: `docs/cli.md`, `crates/engine/src/m27_all_commands_undo_tests.rs`, and `crates/engine/src/tests.rs:12694`.
3. Resolve the **Part 3.5** scope (`StateExtra`/`Marker` dropped, `Table` Option A vs Option B) before implementation starts.
