# M67 Plan Review (Neon)

- **S1 — Hotspot text choices:** Wrong
- **S2 — Grouped choices, drop/return, result after Submit:** Wrong
- **S3 — Media and labels:** OK with changes
- **S4 — Focus and ARIA polish:** OK with changes
- **S5 — Editor names for unnamed custom controls:** OK with changes

---

## Cross-cutting note on tests

The plan says to add DOM-layer tests in `apps/coursecraft-player/src/tests.rs` "where the existing ones run". That is false. `apps/coursecraft-player/src/main.rs:13-14` gates `mod a11y;` behind `#[cfg(target_arch = "wasm32")]`. `apps/coursecraft-player/Cargo.toml` has no `wasm-bindgen-test` dependency, and `apps/coursecraft-player/src/tests.rs` runs only on native desktop. No existing test exercises `AccessLayer` or `web_sys` DOM elements. With dependencies frozen to `Cargo.lock`, DOM-mapping logic (parent nesting, ARIA attributes, `name`, `tabindex`) must live in pure functions in `coursecraft-render::access` tested natively, plus a real browser pass over a published build.

---

## S1 — Hotspot: a text list of choices for screen-reader users

**Verdict: Wrong**

### 1. Are the plan's facts about today's code right?
**No (partly wrong on three key points).**

- **Removing/unchecking a marker does not exist in `coursecraft-logic`.** The plan says "one runtime: grading is unchanged" and "Checking a choice places a marker at the region's centre (use the same input path a click uses...); unchecking removes the marker that lies inside that region." Today `Input` (`crates/logic/src/lib.rs:429-433`) has only `Input::HotspotClicked { x, y }`. `Player::hotspot_clicked` (`crates/logic/src/run/questions.rs:176-228`) only adds markers (replacing the single marker when `markers == 1`, or dropping index `0` when `len >= limit`). There is no `Input` to remove a marker, and `FocusManager` cannot mutate `PlayerState::hotspot_markers`.
- **Locked/answered questions do not render choices as `aria-disabled`.** The plan says "Locked/answered questions: choices are disabled (`aria-disabled`), as other answered controls." In fact, `question_controls` (`crates/render/src/focus.rs:637-639`) returns `Vec::new()` when `player.question_locked() && !player.is_reviewing()`, and `push_base_nodes` (`crates/render/src/access.rs:635-642`) only emits question controls from `list`. Locked questions drop their choices from both focus and `AccessTree` (tested by `locked_question_drops_its_controls` in `crates/render/src/focus/tests.rs:93`). In review mode (`player.is_reviewing()`), `question_controls` returns them as focusable, read-only targets (blocked in `FocusManager::activate` at `crates/render/src/focus.rs:2088-2102`), not `aria-disabled`.
- **Overlap grading direction is stated backwards.** The plan says "a centre inside an overlapping incorrect region still grades as the existing hotspot rule says." Look at `in_correct_region` (`crates/logic/src/run/questions.rs:753-760`): a point inside *any* correct region counts as correct, even if it is also inside an incorrect region. The dangerous case is the reverse: an *incorrect* region whose centre lies inside an overlapping *correct* region will grade as correct when checked.

### 2. Is the design correct and complete? What would break?
**Incomplete and breaks multiple invariants/tests.**

- **Registry golden lock (`crates/engine/src/tests.rs:12793`, `r5_01_registry_golden_lock`):** Widening `params` on `question.add_region` and `question.update_region` in `crates/engine/src/commands/mod.rs:2218-2238` changes the golden table byte length (`27_952`) and FNV-1a hash (`13_804_238_591_202_060_893`). `docs/cli.md:439-440` must match too (`apps/coursecraft-cli/src/tests.rs:1212` checks command docs). The plan notes both, which is good.
- **Byte-identical `course.json` round trips:** Safe if `HotspotRegion::label` uses `#[serde(default, skip_serializing_if = "String::is_empty")]`. Note that all struct literal sites constructing `HotspotRegion` must be updated: `crates/engine/src/commands/question.rs:970,1378` and `crates/engine/src/m27_all_commands_undo_tests.rs:903,912`.
- **Importers, CLI, MCP, AI, Autopilot/`prove`:**
  - `crates/story/src/import/objects.rs` (`clkAreaRect`), `crates/pptx`, and CSV import (`crates/engine/src/commands/csv_import.rs`, which only imports MC/MR/TF/FillIn) do not construct `HotspotRegion`.
  - `apps/coursecraft-mcp/src/tools.rs` reads `coursecraft_engine::registry()` dynamically, so widening `question.add_region`/`update_region` flows to MCP automatically.
  - `crates/engine/src/autopilot.rs:1383-1411` (`prove`) reads `question.regions` and sends `Input::HotspotClicked` at region centres. Adding `label` does not break `prove`.
  - `crates/logic/src/suspend/v2.rs:170-207` (`question_key`) hashes only `r.id` and `r.correct` (leaving wording out by design), and `hotspot_markers` are not in suspend data (`crates/logic/src/lib.rs:957`). `cc2:` is unaffected.
- **Translation export (XLIFF) and Find/Replace are missed:** `crates/format/src/xliff.rs:626-669` exports `prompt`, `choices`, `accepted`, and `pairs`, and `crates/course/src/strings.rs:501-534` walks the same question strings for `course.find`/`course.replace` and spellcheck. Without adding `slide/{sid}/question/region/{id}` to `xliff.rs` (export, source lookup, and apply) and `question/region/{id}` to `strings.rs`, translated courses will leave hotspot screen-reader choices in English.
- **Existing `ui-egui` Question panel sync/flush (`crates/ui-egui/src/question.rs:1820-2075`):** Region edits currently clone `editor.ui.question.regions` and dispatch `question.update_region` via `structural`. A text field for `label` needs a persistent edit buffer or mutating `editor.ui.question.regions[idx].label` and committing on blur/Enter via `question.update_region`, otherwise `flush_pending_edits` (`question.rs:411-459`) will commit the whole question via `question.set` on slide switch instead of `question.update_region`. Also watch `narrow_region` layout (`ui.available_width() < 520.0`) so `uiux_sweep_tests.rs` (`question-s-q-hs`) does not clip.
- **Sighted keyboard users on canvas:** Replacing `FocusTarget::Hotspot` with `FocusTarget::HotspotChoice(region_id)` changes what sighted keyboard users do on the canvas whenever an author labels regions (they now tab through labelled choices instead of moving a crosshair cursor, while seeing a focus ring around the whole image and no visible list on the canvas!). That directly contradicts the reviewer note: *"Sighted mouse and keyboard learners see and do exactly what they do today."* Even worse: a sighted keyboard user tabbing onto the hotspot image sees only a focus ring around the image, with no visible text telling them which choice is focused!

### 3. Anything missing, wrong or risky? Concrete corrections.

- **Is a per-region `label` the right shape for option B?**
  Partly. Per-region `label` is compact, fits `course.json`, translates cleanly in XLIFF, and keeps grading in one runtime. Its limitation is that an author must place real distractor regions on the image to offer wrong choices, and region geometry constrains what can be listed (see overlap and outside-image traps below). If per-region `label` is kept, document those rules clearly and warn in audit when a labelled region's centre lies outside `hotspot_image.frame` or inside another region.
- **How checking/unchecking a choice should work with `coursecraft-logic`:**
  1. **Add an explicit logic input for removal**, e.g. `Input::HotspotMarkerRemoved { index: usize }` (or `Input::HotspotRegionToggled` — better: `Input::HotspotUnmarked { x: f32, y: f32 }` or `Input::HotspotMarkerRemoved { index: usize }` that removes marker `index` and emits `Effect::HotspotMarked { markers }` when unlocked). Do not bypass `coursecraft-logic`. Update `docs/spec/triggers.md` in the same change.
  2. **Coordinates and image-bounds check:** `Player::hotspot_clicked` (`crates/logic/src/run/questions.rs:214`) rejects `(x, y)` if `!point_in_sampled_frame(object.frame, sample.offset, sample.scale, x, y)`. `crates/course/src/validate/questions.rs:49-72` does **not** require a region to lie inside `hotspot_image.frame`! If a region extends past the image (or the image is mid-animation), the region centre `(r.x + r.w * 0.5, r.y + r.h * 0.5)` can fail `point_in_sampled_frame` and place nothing. Fix: clamp/intersect or pick a point inside both the region and the image's sampled frame, or audit-warn when a labelled region's centre falls outside `hotspot_image.frame`.
  3. **Overlapping regions:**
     - If region A and region B overlap at A's centre, placing a marker at A's centre causes **both** A and B to satisfy `region_has_marker` and appear checked at once. Unchecking B then removes A's marker.
     - Worse, if an incorrect region's centre lies inside a correct region, checking the incorrect choice grades as **correct**.
     - Mitigation: when placing a marker for region R, first test R's centre; if it falls inside another labelled region, sample a few interior points of R (e.g. inset grid/quadrants) that lie inside R and outside other regions (and inside `hotspot_image`), falling back to the centre. Also document the overlap caveat in `docs/spec/triggers.md` and consider an audit warning if a labelled distractor's centre lies inside a correct region.
  4. **The `markers` limit (`markers == 1` vs `markers > 1`):**
     - When `markers == 1`, use **`AccessRole::Radio`** inside a **`role="radiogroup"`** (not checkboxes with a `markerLimit` error!). Clicking another choice simply sends `Input::HotspotClicked` at the new region's centre, which replaces the single marker — matching mouse click and radio-button semantics, and avoiding the ungrammatical `"You can mark 1 areas. Uncheck one first."`.
     - When `markers > 1`, use **`AccessRole::Checkbox`** inside `role="group"`. Note that `Player::hotspot_clicked` (`crates/logic/src/run/questions.rs:221-223`) currently evicts index 0 when `len >= limit`, rather than refusing! If checking at limit should do nothing and announce `markerLimit`, either `FocusManager` must check `player.state().hotspot_markers.len() >= limit` before emitting `Input::HotspotClicked` AND return a pending announcement (note: `FocusManager` currently has NO announcement channel to `AccessLayer` — you must add one, e.g. `FocusManager::take_announcement(&mut self) -> Option<String>` read by `PlayerFrame`/`app.rs`), OR logic must emit an effect. Doing it via `FocusManager` (or a new logic `Effect::MarkerLimitReached`) must be designed explicitly; the plan leaves the announcement wiring unspecified.
  5. **Review mode (`player.is_reviewing()`):**
     - `FocusTarget::HotspotChoice(String)` must be added to `is_question_control` (`access.rs:945`), `FocusManager::activate`'s `is_reviewing()` block (`focus.rs:2088`), `target_rect` (`focus.rs:2561`), and `dom_key_action` (`access.rs:218`).
     - In review mode, each `HotspotChoice` should report its review mark (`markCorrect` / `markIncorrect` / `markMissed`) from `region.correct` and whether a marker landed in it — matching `FocusTarget::Choice`.
     - When locked and *not* reviewing, match existing questions (drop from `list`/`AccessTree`, do not invent a one-off `aria-disabled` behaviour that contradicts `locked_question_drops_its_controls`), OR change all question kinds consistently.
  6. **Sighted keyboard user conflict:** If `FocusTarget::HotspotChoice` replaces `FocusTarget::Hotspot`, a sighted keyboard user on the canvas sees a focus ring around the whole image with zero visible indication of which choice is focused! Either keep `FocusTarget::Hotspot` for sighted canvas keyboard mode and expose choices only when `dom_focus_owner` is true, OR paint the focused choice's label as a small accessible caption/pill below the image when focused in keyboard mode.
  7. **Validation & length cap:** Enforce the 200-char trim/cap in `question.add_region` and `question.update_region`, and check whether `validate/questions.rs` should also warn on unsupported scripts (`script_unsupported`) or cap length on raw `course.json` edits.
  8. **Audit rules (`hotspot-alternative`):** Remember `crates/course/src/audit/tests.rs:933` (`every_row_of_the_table_can_fire`) and `docs/spec/course-model.md` accessibility checks table. Also check `examples/showcase/course.json` and `examples/reference-course/course.json` — any existing hotspot slide will start emitting `hotspot-alternative` warnings (warnings do not flip `a11y-check` exit code 1, which only fails on `AuditSeverity::Error`, see `apps/coursecraft-cli/src/lib.rs:668`, but check any test asserting exact finding counts).

### 4. Is the step split and test list sensible?
S1 is too large and mixes model/command/XLIFF/editor changes with player runtime/focus/DOM-grouping changes. **Split S1** into:
- **S1a (Model, commands, XLIFF, audit, editor UI):** `HotspotRegion.label`, `question.add_region`/`update_region`, `xliff.rs`, `strings.rs`, `audit.rs` (`hotspot-alternative`), `ui-egui/src/question.rs`, docs and golden lock.
- **S1b (Runtime + access + focus + DOM):** `Input::HotspotMarkerRemoved` in `coursecraft-logic`, `FocusTarget::HotspotChoice`, `AccessTree` group/choices, review marks, and DOM nesting.
Moreover, **S1b depends on DOM group nesting**, which is currently designed in **S2**! Reorder so the DOM group/container helper (from S2) and frame-ordering fix (from S4 item 11) land **before** S1b.

---

## S2 — Questions speak: grouped choices, drop and return, the result after Submit

**Verdict: Wrong**

### 1. Are the plan's facts about today's code right?
**No (wrong on three critical points).**

- **Missing drop announcement is NOT caused by a "snap animation".** The plan repeats `a11y-review-2026-12-01.md:41`: *"Today `drag_announcement` misses it because during the snap animation one frame has the item released with no target in its label."* There is **no snap animation** in `coursecraft-logic` or `coursecraft-render` — `Player::drag_dropped` (`crates/logic/src/run/intersections_drag.rs:190-222`) updates `self.st.drops` and `self.st.object_offsets` instantaneously.
  - **The real cause is frame ordering in `apps/coursecraft-player/src/app.rs:1250-1278`:**
    1. `playing.frame.show()` runs `focus.update_with_captions()` → `handle_drag_keys()` (`crates/render/src/focus.rs:2360-2373`), which pushes `Input::DragDropped` into `frame_output.inputs` and **immediately sets `self.drag = None`**.
    2. Next, `app.rs:1262` calls `layer.after_frame(...)` **before** `frame_output.inputs` are fed to `playing.handle_input()` (at `app.rs:1276-1278`).
    3. So on that frame, `build_access_tree` sees `held = false` (`pressed = Some(false)`) while `player.state().drops` is **still empty**. The label becomes `"D1"` with no target. `drag_announcement` (`crates/render/src/access.rs:902-910`) sees `!now_pressed && was_pressed && target.is_none()` and returns `None`, then `self.previous` records `pressed = Some(false)`.
    4. At `app.rs:1277`, `playing.handle_input(&Input::DragDropped)` finally populates `player.state().drops`.
    5. On the next frame, `label` is `"D1, on T2"`, but `was_pressed` is now `false`, so `drag_announcement` returns `None` forever. The live region stays stuck on `"Picked up D1"` (or `"D1 over T2"`).
  - That is the **exact same root cause** as S4 item 11 ("one frame late")!
- **Arrow keys do NOT currently move between question choices.** The plan says: *"Keep today's arrow-key behaviour (it already moves between choices)."* In fact:
  - `FocusManager::handle_keys` (`crates/render/src/focus.rs:1537-1753`) has **no** arrow-key handling for `FocusTarget::Choice(_)` (only for `ObjectKind::RadioGroup`, the standalone slide input widget, at line 1635).
  - `FocusManager::captures_arrow` (`focus.rs:1079-1112`) does **not** include `FocusTarget::Choice(_)`.
  - `dom_key_action` (`crates/render/src/access.rs:261-270`) does **not** list `AccessRole::Radio` in `input_key`, so `ArrowLeft`/`ArrowRight` match `chrome_key` and are forwarded to `PlayerFrame::handle_keyboard` (`crates/render/src/player_frame.rs:1156-1194`), which **navigates to the previous/next slide**! `ArrowUp`/`ArrowDown` return `DomKeyAction::Ignore` (which only moves radios in the browser *once* they share a `name`).
- **`QuestionKind::Likert` is omitted.** The plan lists "multiple choice, true/false and multiple response", forgetting `QuestionKind::Likert`, which also emits `FocusTarget::Choice` with `AccessRole::Radio` (`focus.rs:644`, `access.rs:1597`).

### 2. Is the design correct and complete? What would break?
**Major breakage traps in DOM mirror, focus, and live region.**

- **Reusing `AccessRole::RadioGroup` for the choice wrapper will disable every choice in the browser!**
  - Today `AccessRole::RadioGroup` is used for interactive `ObjectKind::RadioGroup` widgets (`access.rs:1355`).
  - `AccessNode::is_disabled_input()` (`access.rs:100-112`) returns **`true`** for `AccessRole::RadioGroup` whenever `target.is_none()`.
  - `a11y.rs:831-834` then writes `disabled=""`, `aria-disabled="true"`, and `tabindex="-1"` onto the `<fieldset>`. In HTML, `<fieldset disabled>` disables **all descendant `<input>` controls** inside it, making every radio button unfocusable and unclickable!
  - Even without `disabled`, `a11y.rs:694,838` sets `tabindex="0"` on `AccessRole::RadioGroup`, adding a bogus extra Tab stop.
- **Forgetting `a11y.rs::reorder()` undoes `parent_element()`.** The plan says *"Change the DOM mirror's `parent_element` so choice nodes nest inside their group."* `a11y.rs::reconcile` (`a11y.rs:563-575`) calls `parent_element` only on element creation, then calls `self.reorder(tree)` (`a11y.rs:890-959`), which reparents every non-table/row/cell node back into `self.items` (or `dialog_parent`)!
- **CSS `position: absolute` double-offset breaks nested choice rects.** `apply_rect` (`a11y.rs:1068-1097`) sets `position: absolute; left: Xpx; top: Ypx` in screen pixels on every node. If a group wrapper (`<div role="radiogroup">` / `<div role="group">`) has a non-zero `left`/`top`, it becomes the CSS containing block for its children, double-offsetting every child radio/checkbox's position!
- **Shared `name` on `<input type="radio">` automatically makes one Tab stop in the browser.** The plan says *"Radios in one question share one `name`"* AND *"One Tab stop for a radio group only if the focus manager can do it without changing what a sighted keyboard user does on the canvas today."* In the web player, the browser owns native `Tab` on `#coursecraft_a11y`. Giving `<input type="radio">` elements a shared `name` **immediately** collapses them into one browser Tab stop (whether or not `FocusManager` changes). Meanwhile `ArrowLeft`/`ArrowRight` on `AccessRole::Radio` will still jump slides unless `dom_key_action` stops treating them as `chrome_key`!
- **`return_if_wrong` cannot be detected from `AccessTree` diff alone.** In `Player::drag_dropped` (`crates/logic/src/run/intersections_drag.rs:160-163,246-256`), `return_if_wrong` calls `send_home`, removing the item from `drops` and emitting `Effect::ItemDropped { item, target: None, offset: (0.0, 0.0) }`. In `AccessTree`, that looks identical to pressing `Escape` (cancel) or deliberately dropping on "back to start". Detecting it by tree diff would falsely speak `"{item} went back"` on `Escape`.
- **Announcing `Effect::QuestionAnswered` directly in `app.rs` races with `newly_visible_layer`.** If `app.rs::handle_input` calls `a11y.announce(...)` on `Effect::QuestionAnswered` (like `Effect::AnswerRequired` at `app.rs:531-536`), then `a11y.after_frame()` subsequently runs `newly_visible_layer` and calls `self.set_live(&layer_text)` — overwriting the result instead of combining them into one announcement!

### 3. Anything missing, wrong or risky? Concrete corrections.

- **How to nest choice nodes in a group in the DOM mirror without breaking focus reconciliation:**
  1. Add new non-interactive container roles to `AccessRole` — e.g. `AccessRole::Group` (`<div role="group">`) and `AccessRole::ChoiceRadioGroup` (`<div role="radiogroup">`), or one `AccessRole::Group` with an attribute/flag — distinct from `AccessRole::RadioGroup` (the standalone input widget). Never return `true` from `is_disabled_input()` for container roles, and never set `tabindex="0"` on them.
  2. Add an explicit `parent: Option<String>` (or `labelled_by: Option<String>`) on `AccessNode` rather than guessing parent by `node.role` alone. Guessing by `AccessRole::Checkbox` breaks if a slide has both a multiple-response question (or hotspot choices) and a standalone `ObjectKind::Checkbox` object after it!
  3. Update **both** `parent_element()` (`a11y.rs:586`) **and** `reorder()` (`a11y.rs:890`) to honour `node.parent` (and still nest inside `dialog_parent` when `player.lightbox_open()` is true). Keep stable `node.key` values so `reorder()` sees `same == true` and does **not** call `insert_before` on already-focused elements (which would blur them in the browser).
  4. Give the group container `left: 0; top: 0; width: 100%; height: 100%` (or `position: static`) in `apply_rect` so children's screen-pixel `left`/`top` are not double-offset.
  5. Give the prompt `<p>` an HTML `id` (e.g. `cc-prompt-{slide_id}`) and set `aria-labelledby` on the group container. Set `name="choice:{slide_id}"` on `AccessRole::Radio` inputs for MC/TF/Likert (and single-marker hotspot choices).
  6. **Fix radio arrow keys cleanly:** In `dom_key_action` (`access.rs:261`), exclude `AccessRole::Radio` from `chrome_key` for `ArrowLeft`/`ArrowRight` (return `DomKeyAction::Ignore` so native browser radio arrows work for all four arrows — Up/Down/Left/Right — without changing slides!), and check that Chromium's radio arrow-key change triggers `click`/`change` in `a11y.rs` (note: browsers fire `change` on arrow-key radio selection, and Chromium fires `click` too, but listening to `change` for `AccessRole::Radio` in `a11y.rs:447` guarantees cross-browser reliability; deduplicate if `click` also fires since `SelectChoice` on a radio is idempotent!). On canvas (`FocusManager`), decide clearly: either keep per-choice Tab on desktop and document the web-vs-desktop difference, or add arrow-key navigation + single Tab stop for single-answer `Choice` groups in `FocusManager` too.
- **Real cause and fix for the missing drop announcement (and `return_if_wrong`):**
  1. Fix the frame ordering in `apps/coursecraft-player/src/app.rs:1250-1278` (see S4 item 11 below): feed `frame_output.inputs` to `playing.handle_input()` (and recompose items / update `AccessTree`) **before** `layer.after_frame()` diffs `previous` vs `current` — OR keep `drag` / drop pending state aligned so `player.state().drops` is updated before `build_access_tree` runs on the drop frame. Fixing `app.rs` fixes **both** S2 item 2 and S4 item 11 at the root!
  2. For `return_if_wrong` (`itemReturned`, `"{item} went back"`): emit it from the drop result, not from a generic `was_pressed && !now_pressed && target.is_none()` diff. Specifically: when `Input::DragDropped { item, target: Some(_), .. }` runs and `Effect::ItemDropped { item, target: None, .. }` comes back (meaning the runtime rejected the target via `return_if_wrong`, not an Escape cancel or deliberate drop-home), announce `fill(course.chrome_string("itemReturned"), &[("item", item_label)])` — and also cover mouse drops! (Even cleaner: record a `last_returned_item` or `Effect::ItemReturned`? Wait: adding a new `Effect` changes serialized effect logs and `docs/spec/triggers.md`, so checking `(Input::DragDropped { item, target: Some(_), .. }, Effect::ItemDropped { item: e_item, target: None, .. })` or passing a pure helper `returned_item_announcement` avoids changing the `Effect` schema while staying accurate.)
  3. Also handle draggable objects (`ObjectKind` with `drag: Some(DragSpec { return_on_miss: true, .. })`): check whether `itemDropped` works for `FocusTarget::Object` drags too (`access.rs:1548-1566` uses `player.dropped_target(id)`, which has the exact same `app.rs` ordering bug!).
- **Where the "result after Submit" announcement should come from:**
  - Do **not** announce it separately in `app.rs::handle_input` on `Effect::QuestionAnswered`, or it will collide with `newly_visible_layer` in `a11y.after_frame()`.
  - Instead, store a small pure summary on `AccessTree` (e.g. `question_answer: Option<(String, u32, bool, bool)>` = `(slide_id, attempts, correct, still_open)` for non-survey questions, read from `player.state().answers.get(&slide.id)` and `slide.question`).
  - In `announcement(previous, current, player)` (`crates/render/src/access.rs:741`): when `heading_key` is unchanged and `current.question_answer` has a higher `attempts` count than `previous.question_answer` (for the same slide), format `answerCorrect` / `answerIncorrect` / `answerTryAgain`. Then inspect `newly_visible_layer(previous, current, player)` in the **same** call: if it is non-empty, return `"{result}. {layer_text}"` (or `"{result}\n{layer_text}"`); if empty (like `reference-course`'s Try Again layer with only a Retry button, or a question with no feedback layer), return `result` alone.
  - Note: check for redundant phrasing when default layers already begin with `"Correct!"` (`crates/engine/src/commands/question.rs:538`) — e.g. avoid `"Correct. Correct!"` if desired, or document the exact combined format in `docs/spec/triggers.md`.
  - This keeps `announcement()` 100% pure and unit-testable in `crates/render/src/access/tests.rs` without wasm glue.

### 4. Is the step split and test list sensible?
**Reorder and split.** Move S4 item 11 (frame ordering in `app.rs`) **before** S2, because S2's drop announcement depends directly on it. Split S2 into:
- **S2a:** DOM group/parent nesting + grouped choices (MC, MR, TF, Likert) + radio `name` + `dom_key_action` radio arrow fix.
- **S2b:** Drop & return announcements + result-after-Submit announcement.

---

## S3 — Media and labels

**Verdict: OK with changes**

### 1. Are the plan's facts about today's code right?
**Partly.**

- `content_node` (`crates/render/src/access.rs:1082`) indeed returns `None` for `ObjectKind::Audio { .. } | ObjectKind::Video { .. }`, and `compose.rs:2380-2382` does emit a `DrawItem` (`Visual::Audio`) for slide/layer audio, so `object_item` will find both.
- **Wrong about `control-name` in `audit.rs`:** The plan says *"extend the `control-name` rule to clickable objects of any kind (an object with a click trigger, or in the focus list) that would be read by a role word only, and to videos/audio without a description when they are clickable."*
  - In fact, `audit.rs::check_control_name` (`crates/course/src/audit.rs:273-286`) **already** flags any object with a click/hover trigger (`has_pointer_trigger`, line 1105) when `has_label` and `has_description` are false — including clickable `Video`, `Audio`, `Shape { text: None }`, `Path`, `Icon`, `Web`, and `Lottie`!
  - Why did `s06-vid` in `examples/reference-course/course.json:782` escape `control-name`? Because `s06-vid` has **no click trigger** — it is focusable because `Player::keyboard_objects` (`crates/logic/src/run/mod.rs:2577`) and `focus_order_candidates` (`crates/render/src/focus.rs:315`) make **every** `ObjectKind::Video` keyboard-focusable (click/Enter toggles video playback), whereas `audit.rs::is_interactive` (`crates/course/src/audit.rs:1089-1103`) does **not** include `ObjectKind::Video { .. }`!
- **Incomplete list of ID / hardcoded English fallbacks in `access.rs`:**
  - ID fallbacks exist at four sites, not just two: `target_node` for `FocusTarget::Object` (`access.rs:1542`), `target_node` for `FocusTarget::DragItem` (`access.rs:1793`), `interactive_group_label` (`access.rs:2551`, `group.id.clone()`), and `object_label` (`access.rs:2727`, `Some(object.id.clone())`). Plus defensive fallbacks in `SequenceMove` (`1637`), `DrawerRow` (`2009`), `ResourceRow` (`2041`), `GlossaryTerm` (`2066`), and `link_label` (`2355`).
  - Hardcoded English role fallbacks also exist in `access.rs` (not in `CHROME_STRINGS` yet): `"Table"` (`1044, 1171`), `"Text field"` (`1048`), `"Slider"` (`1066`), `"Checkbox"` (`1070`), `"Radio group"` (`1074`), `"Timer"` (`1076`), `"Progress meter"` (`1079`), `"Input"` (`1304`), `"Marker"` (`1507`).

### 2. Is the design correct and complete? What would break?
**Two existing tests WILL BREAK as written.**

1. **`crates/render/src/access/tests.rs:1007` (`no_learner_facing_english_default_remains_with_overrides`) WILL FAIL:**
   That test collects every default in `CHROME_STRINGS` with `text.len() >= 5` and asserts `!node.label.contains(default)` across every slide of `examples/showcase/course.json`. `examples/showcase/course.json` has base-layer text `"Video and Audio Support"` (line 142), button `"Play Video"` (line 193), and `"Status: Video not finished"` (line 223). Adding `("video", "Video")` and `("audio", "Audio")` (both length 5) to `CHROME_STRINGS` will immediately trip that assertion! Fix the test's filter (e.g. compare exact label or exclude course content words, or only check chrome/fallback keys) rather than removing the test.
2. **`crates/course/src/audit/tests.rs:973` (`a_well_formed_slide_has_no_findings`) WILL FAIL:**
   Line 979 adds `video("v", false, Some("v.vtt"))` with no `description` and no `name`, and asserts `findings(&course) == Vec::new()`. If `audit.rs::is_interactive` adds `ObjectKind::Video { .. }`, that test fails immediately (and `reference-course` / `showcase` videos without descriptions will emit new `control-name` errors, which flip `coursecraft-cli a11y-check` to exit code 1!). Decide explicitly whether a bare `Video` without `description` should be an `Error` or `Warning`, and update `a_well_formed_slide_has_no_findings` (and any example course tests that run `a11y-check`).
3. **Note on `target_node` vs `content_node` for `Video`:** Because live `Video` is in `keyboard_objects()`, it goes through `target_node(FocusTarget::Object)` (role `Button`), NOT `content_node`. `content_node` only sees `Video` when it is disabled or behind a `prevent_base_clicks` layer, whereas non-clickable `Audio` always goes through `content_node`. Both paths must use the same label rule (and `master_content_node` at `access.rs:2392` currently ignores `Audio`/`Video` too).

### 3. Anything missing, wrong or risky? Concrete corrections.

- **Role for `Audio` in `content_node`:** Do not give `Audio` `AccessRole::Image` (`<img alt="Audio">`), or screen readers will announce `"Audio, graphic"` / `"image"`. Use `AccessRole::Text` (`<p>`) for `Audio` (and consider `AccessRole::Image` only for visual `Video`, or `AccessRole::Text` for both). Also: if an `Audio` object has no `description` and is just background narration, emitting `"Audio"` on every slide with narration may add noise — consider reading `description` when set, and falling back to `"Audio"` only when `name` is set or when it is interactive (or confirm the intended behaviour in `docs/spec/triggers.md`).
- **Consistency between `object.name` and `audit.rs::has_label`:** Notice `access.rs:1541` falls back to `object.name` before the role word, while `audit.rs::has_label` (`audit.rs:1154-1175`) ignores `object.name` for everything except `ScrollPanel`! That means an author who gives a clickable shape `name: "Close"` (no `description`) gets `"Close"` read by the player, yet `audit.rs` still flags `control-name` — OR if `access.rs` drops `object.name`, existing objects relying on `name` lose their spoken name. Keep `object.name` vs `description` behaviour consistent and document it.
- **Check `interactive_group_label` (`access.rs:2551`):** Replace `group.id.clone()` with the `button` chrome string, and audit interactive groups with no label (`slide.groups` are not checked by `control-name` today!).
- **Check `CHROME_STRINGS` font test:** `crates/render/src/tests.rs:9173` checks every character in `CHROME_STRINGS` resolves in Inter Proportional & Monospace (plain ASCII English passes, just avoid exotic glyphs).

### 4. Is the step split and test list sensible?
Yes. S3 is self-contained and clean once the two breaking test interactions are accounted for.

---

## S4 — Focus and ARIA polish (items 7–12)

**Verdict: OK with changes**

### 1. Are the plan's facts about today's code right?
**Mostly yes, with important nuances missed in `a11y.rs`, `app.rs`, and `course` triggers.**

- **Start gate (7):** True — `a11y.rs:184-188` removes `self.start_button` while it holds focus, dropping `document.activeElement` to `<body>`, and `push_focus` does not run because `focus.keyboard_mode()` is false and `dom_owns_focus()` is now false.
- **Outline tabs and locked items (8):** True — `a11y.rs:722` sets `aria-selected` and `a11y.rs:845` also sets `aria-pressed` (via `access_aria_pressed` at `access.rs:322`); `Next` (`access.rs:1952`) and `DrawerRow` (`access.rs:2020`) put `"locked"` in `node.value`, which becomes `aria-description="locked"`; `DrawerRow` has no `aria-current`.
- **Hints (9):** True — `a11y.rs:854-861` writes `aria-description`.
- **Seek and volume (10):** True — `ChromeButton::Seek` (`access.rs:1874`) and `ChromeButton::Volume` (`access.rs:1904`) set `value` (`aria-valuetext`) with `options: Vec::new()`, so `aria-valuemin`/`max`/`now` are missing.
- **One frame late (11):** True — caused by `app.rs:1251-1278` calling `layer.after_frame()` *before* `for input in frame_output.inputs { playing.handle_input(...) }`.
- **Timed slides (12):** Needs verification against the model — there is **no** `Slide::auto_advance` field (`crates/course/src/model/types.rs:1138-1194`). Moving on by itself is purely trigger-based (`Event::TimelineEnds`, `Event::TimelineReaches`, `Event::TimerEnds` paired with `Action::JumpToSlide` or `Action::ExitCourse`).

### 2. Is the design correct and complete? What would break?
**Five concrete traps will break the player or tests if implemented naively.**

1. **`update_element` strips `tabindex="-1"` from the slide heading (`a11y.rs:840-842`)!**
   ```rust
   } else if element.get_attribute("tabindex").as_deref() == Some("-1") {
       let _ = element.remove_attribute("tabindex");
   }
   ```
   If `create_element` sets `tabindex="-1"` on `AccessRole::Heading` (`<h1>`), `update_element` immediately deletes it on the very same frame, so `focus_without_scroll(&heading)` fails and focus stays on `<body>`!
2. **Adding `"min"/"max"/"now"` to Seek/Volume `node.options` flips them from `<button>` to `<input type="range">` (`a11y.rs:619-625`)!**
   `create_element` checks `if node.options.iter().any(|(name, _)| name == "min") { "input" } else { "button" }`. Adding `"min"` to `ChromeButton::Seek`/`Volume` silently changes their element type, switches from `textContent` to `aria-label`, and adds `step="any"`. Either intentionally make them `<input type="range">` (and update comments/tests) OR distinguish chrome sliders (`!node.screen`) in `create_element`.
3. **Locked `Next` / `DrawerRow` must NOT use `is_disabled_input()`.**
   `a11y.rs:831-834` sets HTML `disabled=""` AND `tabindex="-1"` when `node.is_disabled_input()` is true, removing the button from Tab order. Locked `Next` and `DrawerRow` are still in `focus.list()` (`target: Some(...)`), so they need a separate `disabled: bool` field on `AccessNode` that sets `aria-disabled="true"` **without** HTML `disabled` or `tabindex="-1"`. Also **keep `"locked"` in `CHROME_STRINGS`** (`crates/course/src/model/types.rs:40`): `crates/course/src/validate/mod.rs:452` rejects any `course.strings` key not in `CHROME_STRINGS`, so deleting `"locked"` would break old courses that override it!
4. **Hidden `aria-describedby` elements inside `self.items` break `reorder()` AND cause double reading.**
   - `reorder()` (`a11y.rs:946-957`) walks `parent.first_child()` / `next_sibling()`. Any extra `<span>` inside `self.items` breaks the anchor walk, causing `insert_before` on every element on every frame (which blurs focused controls!).
   - Putting visually-hidden description `<span>`s inside `<main id="coursecraft_a11y">` *without* `aria-hidden="true"` makes screen readers in browse/virtual-cursor mode read every hint **twice** (once on the control via `aria-describedby`, and again as stray text on the slide).
5. **Moving `layer.after_frame()` below `playing.handle_input()` in `app.rs` without recomposing breaks `newly_visible_layer` and slide transitions!**
   At `app.rs:1261`, `items = playing.view.last_items()` was composed *before* `frame_output.inputs` ran. If `handle_input` shows a feedback layer or jumps slides, and `layer.after_frame()` runs with the stale `items`, then `content_node` (`access.rs:976`) returns `None` for every new object on the new layer/slide, breaking `newly_visible_layer` and emitting empty slides for one frame!

### 3. Anything missing, wrong or risky? Concrete corrections.

- **Start gate focus (item 7):**
  - Check whether focus was on `self.start_button` **before** calling `button.remove()` in `sync_start_gate(None)`.
  - Exempt `AccessRole::Heading` from stripping `tabindex="-1"` in `a11y.rs:840-842`.
  - After `reconcile(&tree, transform)` runs on the frame `start_button` is removed, if focus was on `start_button` (or `start_from_dom` triggered), focus the `AccessRole::Heading` element with `focus_without_scroll`. Because `Heading` has `target: None`, `focusin` will not spuriously turn on `FocusManager::keyboard_mode` for mouse users, and the next `Tab` moves naturally into the first slide control.
- **Outline tabs and locked items (item 8):**
  - Add `AccessRole::TabList` (`<div role="tablist">`), emitted in `push_chrome_nodes` (`access.rs:506`) right before any `ChromeButton::DrawerTab` sequence (works for both the modal drawer AND the docked sidebar layout!). Handle `TabList` in both `parent_element` and `reorder`, with `left: 0; top: 0; width: 100%; height: 100%` so tabs aren't double-offset.
  - In `access_aria_pressed` (`access.rs:315`), return `None` for `AccessRole::Tab`.
  - Add `disabled: bool` and `current: bool` fields to `AccessNode` (or `aria_current: Option<&'static str>`). Set `aria-disabled="true"` (only) when `node.disabled` and `node.target.is_some()`, and `aria-current="page"` when `node.current`. Update any `access/tests.rs` assertions that checked `value == Some("locked")`.
- **Hints with `aria-describedby` (item 9):**
  - Create a dedicated sibling container `descriptions: Element` inside `self.root` (outside `self.items`) with `aria-hidden="true"` and visually-hidden CSS (or `hidden`). Per AccName 1.2, `aria-describedby` still computes descriptions from `aria-hidden="true"` elements, while browse mode ignores them and `reorder()` never sees them.
  - Sanitize/generate unique IDs (`cc-desc-{i}` or key-derived safe IDs) and clean up stale description elements in `remove_extra` and when a node's description becomes `None`.
- **Seek and volume sliders (item 10):**
  - For `Seek`: `min = 0`, `max = info.duration_ms` (or whole seconds), `now = info.elapsed_ms`.
  - For `Volume`: `min = 0`, `max = 100`, `now = (frame.volume() * 100.0).round() as i32`.
  - Guard `create_element` (`a11y.rs:620`) so chrome sliders keep `<button role="slider">` (or explicitly switch to `<input type="range">` and verify `update_element` + `dom_key_action`).
- **One frame late (item 11):**
  - The root cause is `app.rs:1250-1278`.
  - Clean fix: run `for input in frame_output.inputs { playing.handle_input(&input, Some(ui.ctx())); }` **before** `layer.after_frame()`. When `post_paint_dispatched` is true (i.e. inputs changed `playing.player`), rebuild `items` via `coursecraft_render::compose(&playing.player)` (and call `playing.frame.focus_mut().rebuild(...)` for the new player state) before passing them to `layer.after_frame()`. Note: `compose(&playing.player)` is pure and cheap, and only runs on frames that actually dispatched an input! Verify desktop/wasm performance and test that `DragDropped` announces `"dropped"` on the same frame and `newly_visible_layer` sees the new layer's text on the same frame.
- **What "moves on by itself" means for `timed-advance` (item 12):**
  - `Slide` (`crates/course/src/model/types.rs:1138`) has **no** `auto_advance` field. Moving on by itself means an enabled trigger (`!trigger.disabled`) on the slide (or its layers) where:
    1. **Slide timeline auto-advance:** `when` is `Event::TimelineEnds { layer: None }` or `Event::TimelineReaches { layer: None, .. }` AND `action` is `Action::JumpToSlide { .. }` or `Action::ExitCourse` (skip if `action` is only `ShowLayer`/`ChangeState`/`SetVariable`, and skip `Event::TimelineEnds { layer: Some(_) }` unless that layer auto-shows and jumps the slide — keep false positives low by starting with base `layer: None`).
       - Exempt if the learner has a pause control (`effective_player.show_bar` is true — wait: when `show_bar` is true, the player strip **always** has Play/Pause once started, see `focus.rs:422`! Wait: check whether `show_bar: true` counts as "a pause control" or whether authors still violate WCAG 2.2.1 when a 5s slide auto-jumps before a learner can find Pause! If `show_bar == true` exempted every slide, `timed-advance` would almost never fire because `show_bar` defaults to `true`!).
       - **Concrete rule to avoid both false positives and dead rules:** Warn on `Event::TimelineEnds { layer: None }` / `Event::TimelineReaches { layer: None, .. }` → `JumpToSlide` / `ExitCourse` whenever `slide.duration_ms > 0` and there is **no** on-slide pause trigger (`Action::PauseTimeline { timeline: None | Some(TimelineTarget::Slide) }` on a click/key event) AND either `!effective_show_bar` OR the trigger has no condition guarding learner readiness — or more simply: always warn as `AuditSeverity::Warning` (WCAG 2.2.1) when a base timeline trigger unconditionally jumps slides or exits the course, unless a slide control pauses the timeline, because a hidden/bottom transport bar does not stop a timed redirect on its own (and note in the fix message: "Remove the automatic jump, let the learner use Next/Continue, or add a pause control").
       - Note: `NextRequirement::TimelineEnds` (`crates/course/src/model/types.rs:938`, used in `reference-course` and `healthy-habits`) **locks** Next until the timeline ends; it does **not** move on by itself and must NOT trigger `timed-advance`.
    2. **Timer auto-advance:** An `ObjectKind::Timer` on the slide (especially `autostart: true`, or started by `TimelineStarts`) with an enabled `Event::TimerEnds { timer }` trigger whose action is `Action::JumpToSlide { .. }`, `Action::ExitCourse`, or `Action::SubmitQuestion` (auto-submitting a timed quiz), when there is no enabled trigger on the slide with `Action::PauseTimer { timer }` or `Action::ResetTimer { timer }`. (Check `examples/reference-course` and `examples/healthy-habits`: their `timer_ends` triggers only do `set_variable` / `show_layer` / `change_state`, so they will NOT false-positive!)

### 4. Is the step split and test list sensible?
**Reorder and split.** Pull **item 11** (`app.rs` input-before-`after_frame` ordering) out into a small prerequisite step **before S2** (it fixes S2's drop announcement at the root). Keep items 7–10 together as DOM/ARIA polish, and put item 12 (`timed-advance` audit) either at the end of S4 or with S3's audit work.

---

## S5 — Editor: names for unnamed custom controls (item 13)

**Verdict: OK with changes**

### 1. Are the plan's facts about today's code right?
**Yes, with one important detail about how `uiux_sweep_tests.rs` checks names.**

- The nine listed files (`icon_ui.rs`, `media_library.rs`, `course_map.rs`, `font_picker.rs`, `variables.rs`, `triggers.rs`, `focus_order.rs`, `status.rs`, `course_settings.rs`) really do have custom `Sense::click()` / `Sense::click_and_drag()` regions without `widget_info`. Across `crates/ui-egui/src/`, there are 82 `Sense::click` matches across 32 files.
- In `crates/ui-egui/src/test_harness.rs:1209-1324`, `check_tooltips_and_disabled_with` only inspects nodes whose AccessKit role is in `is_interactive_role` (`Button`, `CheckBox`, `RadioButton`, `Tab`, `ComboBox`, `MenuItem*`, `Switch`), and only emits `missing-accessible-name` for `Role::Button` when `is_icon_or_short_symbol(node.label)` is true. Plain `ui.allocate_exact_size(..., Sense::click())` does **not** emit `Role::Button`, so the sweep was blind to them!

### 2. Is the design correct and complete? What would break?
**Existing `uiux_sweep_tests.rs` checks WILL CATCH new failures once `widget_info` is added.**

1. **`check_hit_targets` (`crates/ui-egui/src/test_harness.rs:1245-1278`) will start checking every newly-named custom button!**
   Once a custom `Sense::click()` area calls `response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ...))`, its AccessKit role becomes `Role::Button` (`is_interactive_role == true`). `check_hit_targets` enforces a minimum `24x24` pt hit target on every `Role::Button`! Small custom clickable controls — such as status bar pills (`crates/ui-egui/src/status.rs:653`, `pill_h`), compact rows in `font_picker.rs:118` (`CONTROL_COMPACT`), or compact chips/swatches in `course_settings.rs` / `triggers.rs` — will fail `hit-target-too-small` in `uiux_sweep_tests.rs` if under 24 pt tall! (Remember `crates/ui-egui/src/uiux_allowlist.rs:16` has a hard cap of 20 allowlist entries, with 7 already used.)
2. **Short labels (<= 2 chars) fail `missing-accessible-name`:** `is_icon_or_short_symbol` (`test_harness.rs:1225-1242`) rejects any button label with `<= 2` characters (except `"OK"`, `"No"`, `"On"`). Every `widget_info` label must be a clear descriptive phrase (>= 3 chars), never `"X"`, `"+"`, or `"1"`.
3. **Missing surfaces in `uiux_sweep_tests.rs`:**
   `crates/ui-egui/src/snapshot.rs:206-318` (`WINDOWS`) already covers `icons`, `media-library`, `fonts`, `course-settings`, and `uiux_sweep_tests.rs:309` covers `course-map`, `bottom-variables`, `bottom-triggers`, and the status bar. However:
   - `focus_order` (`show_focus_order_window`, `crates/ui-egui/src/focus_order.rs:224`) is **not** in `WINDOWS` and is not swept by `uiux_sweep_tests.rs`.
   - `font_picker.rs` dropdown rows (`line 667`) only render while the font picker popup is open; `window-fonts` opens the custom-fonts manager, not the Format inspector's font dropdown.
   - `media_library.rs` only shows media tiles when the showcase course has media loaded in the library.

### 3. Anything missing, wrong or risky? Concrete corrections.

- **Scope the `Sense::click` sweep realistically:** Searching all 82 `Sense::click` sites in `crates/ui-egui/src/` includes canvas hit areas (`canvas/mod.rs`), timeline scrubbers/bars (`timeline.rs`, `timeline_bars.rs`), eyedropper (`eyedropper.rs`), and test harness dummies (`test_harness.rs:2235`). Explicitly exclude the slide canvas (already out of scope) and test files, and inspect each remaining hit before adding `WidgetType::Button` (use `WidgetType::Button` for buttons/tiles/rows, or `WidgetType::Label`/appropriate type when it is not a button, and verify bounds >= 24×24 or resize cramped controls).
- **Add `focus-order` to `uiux_sweep_tests.rs` (or a dedicated test)** and add a targeted harness test for the opened `font_picker` popup and populated `media_library` so the new `widget_info` names are actually exercised.
- **Check `tl!` usage:** Fixed UI strings go through `crate::tl!`, and interpolated labels (like `"Select icon {name}"` or `"Edit slide {title}"`) must use `craft_i18n::fmt(crate::tl!(...), &[...])`, never string concatenation (`docs/contributing.md:34-35`).

### 4. Is the step split and test list sensible?
Yes, S5 is cleanly independent of S1–S4 and can run last (or in parallel). Keep the scope bounded to the named panels/dialogs plus straightforward `Sense::click` controls, excluding the canvas and timeline track.

---

## Suggested Reordering for M67

1. **S0 (from S4 item 11):** Fix `apps/coursecraft-player/src/app.rs` so `frame_output.inputs` are handled (and `items`/focus refreshed when inputs fired) before `AccessLayer::after_frame()`.
2. **S1a (Model + commands + XLIFF + audit + editor):** Add `HotspotRegion.label`, widen `question.add_region`/`update_region` (+ golden lock & `docs/cli.md`), add XLIFF + `strings.rs` support, add `hotspot-alternative` audit rule, wire editor UI.
3. **S2a (DOM grouping + choices):** Add non-input container roles (`Group` / `ChoiceRadioGroup` / `TabList`) and explicit parent nesting in both `parent_element` and `reorder` (with CSS positioning fix), group MC/MR/TF/Likert choices with `aria-labelledby` and radio `name`, fix `dom_key_action` for radio arrows.
4. **S1b (Hotspot runtime + player choices):** Add `Input::HotspotMarkerRemoved` in `coursecraft-logic`, implement `FocusTarget::HotspotChoice` (radios for `markers == 1`, checkboxes + `markerLimit` for `markers > 1`, safe interior point picking, review marks, sighted keyboard ring/label), reusing S2a's group nesting.
5. **S2b (Announcements):** Fix drop + `return_if_wrong` (`itemReturned`) announcements and add pure `AccessTree`-driven result-after-Submit announcement merged with `newly_visible_layer`.
6. **S3 (Media and labels):** Read `Audio`/`Video` in `content_node`, replace ID fallbacks with chrome role words (updating `no_learner_facing_english_default_remains_with_overrides`), align `control-name` with `keyboard_objects` (updating `a_well_formed_slide_has_no_findings`).
7. **S4 (Focus, ARIA polish, timed-advance audit):** Start-gate focus to heading (fixing `tabindex="-1"` stripping), `TabList` + drop `aria-pressed` on tabs + `aria-disabled`/`aria-current`, `aria-describedby` in a dedicated `aria-hidden="true"` container outside `self.items`, Seek/Volume slider min/max/now (without accidentally flipping `<button>` to `<input>`), and `timed-advance` audit rule.
8. **S5 (Editor custom control names):** Add `widget_info` to the listed custom controls (checking 24×24 hit targets and `tl!`) and cover `focus-order`, `font_picker`, and `media_library` in tests.
