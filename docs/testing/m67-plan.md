# M67 plan: screen-reader fixes in the web player (hotspot text choices, announcements, grouping, labels)

Source: the accessibility review `docs/testing/a11y-review-2026-12-01.md` (same folder; read it first, it has
the browser evidence and file references). The owner decided on 2026-12-01:
- Hotspot (review item 1): **option B**, an author-written text version of the question as a list of
  choices for screen-reader users.
- Everything else in the review: do it ("rest all are okay"), except making the editor canvas fully
  usable without sight (too large; out of scope).

Base: `main` at `4f43a961` (0.8.3 plus PR #22, Luca's suspend `cc2:` format and slide uids). The
`CHANGELOG.md` already has an "Unreleased" section from PR #22: add M67's lines there.

> **Reviewer notes (override the plan):**
> - **Confirm every item in the current code first.** References were checked on 2026-12-01 and may have moved.
> - Smallest safe change. Keep every CourseCraft rule: never crash (no unwrap/expect/panic in non-test
>   code; input-derived numbers are hostile), everything is a command, **one runtime** (play-time behaviour
>   only in `coursecraft-logic`; the access tree and focus manager in `coursecraft-render`; the DOM mirror in
>   `apps/coursecraft-player/src/a11y.rs` only mirrors), layering (`cargo xtask layers`), wasm stays working
>   (build the web player after each player step), clean-room wording, every editor string through `tl!`.
> - **Sighted mouse and keyboard learners see and do exactly what they do today** unless a step says
>   otherwise. Old courses load, save byte-identical and play the same (new fields are omitted when empty).
> - Learner-facing words are **chrome strings**: add each new one to `CHROME_STRINGS` in
>   `crates/course/src/model/types.rs` (so authors can override and translate it, and the translation
>   export picks it up), never hard-coded English in the player.
> - Runtime behaviour changes → `docs/spec/triggers.md` (accessibility section) in the same step. Model
>   changes → `docs/spec/course-model.md`. New or widened commands → `docs/cli.md`. Editor UI → `docs/ui/`
>   tables and `docs/ui/feature-parity.md` with its summary counts. `CHANGELOG.md` lines under "Unreleased"
>   in plain words, committed by hand (the driver leaves CHANGELOG.md out).
> - Every step adds tests that fail without it: access-tree tests in `crates/render/src/access/tests.rs`,
>   focus tests in `crates/render/src/focus/tests.rs`, DOM-layer tests in `apps/coursecraft-player/src/tests.rs`
>   where the existing ones run, logic tests for any grading path. Dependencies: only what is in `Cargo.lock`.
> - Mind the suspend format: hotspot markers are already saved/graded as today; this milestone must not
>   change `cc2:` encoding (PR #22) — if it seems to need to, stop and report.

> **Plan check by Gemini 4 Neon (2026-12-01), accepted by Claude. These override the steps below.**
> The full check is in `docs/testing/m67-plan-check.md`; follow it wherever it is more specific (file and
> line references, traps, test lists). Decisions on its open questions:
> - **Step order:** S0 → S1a → S2a → S1b → S2b → S3 → S4 → S5 (as the check's "Suggested Reordering").
> - **S0 (new, was S4 item 11):** in `apps/coursecraft-player/src/app.rs`, handle `frame_output.inputs` before
>   `AccessLayer::after_frame()`, and when any input was dispatched recompose the items (and rebuild focus)
>   so the access tree sees the new state on the same frame. This is the real cause of the missing drop
>   announcement (there is no snap animation) and of "one frame late". Check desktop and wasm perf.
> - **Tests:** the DOM layer only builds for wasm and has no test harness. Put the DOM decisions (parent
>   nesting, `name`, roles, ARIA values) in pure functions in `coursecraft-render::access` and test them
>   natively; the a11y.rs side stays a thin mirror. Build the web player after every player step.
> - **S1a/S1b hotspot:**
>   - Region `label` is the shape. Add it to XLIFF export/apply (`crates/format/src/xliff.rs`) and to
>     find/replace/spellcheck (`crates/course/src/strings.rs`). Update every `HotspotRegion` literal.
>   - New logic input `Input::HotspotMarkerRemoved { index }` (unlocked only; same effect the add path
>     emits), with spec. Choices send `HotspotClicked` / `HotspotMarkerRemoved` only.
>   - Marker point for a choice: a point inside that region, inside the hotspot image's sampled frame,
>     and outside every other region if one exists (try the centre, then an inset grid); fall back to the
>     centre. Audit warning when a labelled region's centre is outside the image or a labelled incorrect
>     region overlaps a correct one.
>   - `markers == 1`: radios in a radiogroup (choosing another moves the one marker, as a click does).
>     `markers > 1`: checkboxes in a group; at the limit the FocusManager refuses and announces the new
>     chrome string `markerLimit` ("You can mark {n} areas. Uncheck one first.") through a new pure
>     announcement channel (`FocusManager::take_announcement`, read into the access announcement).
>   - Locked and not reviewing: drop the choices like every other question kind. Review mode: read-only
>     choices with review marks, like `FocusTarget::Choice`. Add `HotspotChoice` everywhere the check lists.
>   - Sighted keyboard users: when regions are labelled, keyboard mode uses the choices for everyone
>     (this also helps keyboard-only learners); the focus ring goes round the whole image, and the focused
>     choice's label is drawn as a small caption pill under the image (theme chrome colours, ≥ 4.5:1).
>   - Audit `hotspot-alternative` warnings as planned; update `every_row_of_the_table_can_fire` and the
>     course-model accessibility table; check sample courses' finding counts.
> - **S2a grouped choices:** new non-input container roles (`Group`, `ChoiceRadioGroup`, later `TabList`),
>   never disabled and never tabbable; explicit `parent` on `AccessNode`; honour it in both
>   `parent_element` and `reorder`; containers positioned so children are not double-offset. Include
>   Likert. Radios share `name="choice:{slide}"`, so the browser gives the group one Tab stop and native
>   arrow keys move and select (listen to `change` as well as `click`, idempotent); `dom_key_action` must
>   stop sending Left/Right on a radio to slide navigation. The canvas FocusManager keeps today's
>   per-choice Tab on desktop; document the web/desktop difference in the spec.
> - **S2b announcements:** drop announced on the same frame (after S0); `itemReturned` only when a
>   `DragDropped` with a target came back as `ItemDropped` with no target (not on Escape), mouse drops too,
>   and free-drag objects with `return_on_miss`. Result after Submit comes from the pure access tree
>   (attempt count went up), merged with the new layer's text into one announcement; skip the result word
>   when the layer text already starts with it ("Correct!").
> - **S3:** Video is keyboard-focusable today but not in the audit's `is_interactive`: add it, with a
>   **warning** (not an error) for a focusable video with no description, so `a11y-check` exit codes on
>   existing courses don't flip. Audio: read its description when set; no "Audio" word for undescribed
>   background audio. Replace every id fallback the check lists (including groups); move the hard-coded
>   English role words to `CHROME_STRINGS`; fix `no_learner_facing_english_default_remains_with_overrides`
>   so it checks fallbacks, not course words. Leave `object.name` handling as today (note it in the report).
> - **S4:** keep `tabindex=-1` on the heading (don't strip it); focus the heading after the gate only if
>   focus was on the Play button; `TabList`; no `aria-pressed` on tabs; new `disabled` (aria-disabled only,
>   still tabbable) and `current` fields; keep the `locked` chrome string (old overrides validate against
>   it); hint elements in their own `aria-hidden` container outside the items list; seek/volume values
>   without turning them into range inputs. `timed-advance` (warning): an enabled base-timeline
>   `TimelineEnds`/`TimelineReaches` trigger that jumps or exits with no on-slide pause trigger, and a timer
>   whose `TimerEnds` jumps, exits or submits with no pause/reset trigger. `NextRequirement::TimelineEnds`
>   is not a timed advance.
> - **S5:** as the check says: real `WidgetType`s, ≥ 24×24 hit targets (or resize), labels ≥ 3 characters,
>   `craft_i18n::fmt(tl!(…))` for names with data, no canvas/timeline-track/test sites; sweep the focus-order
>   window, the open font picker and a populated media library.

## S1 — Hotspot: a text list of choices for screen-reader users (review item 1, option B)

Model:
- `HotspotRegion` gains `label: String` (`#[serde(default, skip_serializing_if = "String::is_empty")]`): the
  author's text for that area ("Boxes stacked too high", "Fire extinguisher"). Distractor (incorrect)
  regions can be labelled too, which keeps the list fair.
- `question.add_region` / `question.update_region` accept `"label"?: string` (trim; cap at 200 characters;
  undoable as today). Update the command registry golden lock and `docs/cli.md`.
- Validation: none for empty labels. Audit (`crates/course/src/audit.rs`): new warning rule
  **`hotspot-alternative`** when a hotspot question has no labelled region: "Screen-reader users can't answer
  this hotspot. Give its areas a screen-reader label." Also warn when only correct regions are labelled
  (the list would give the answer away): "Label some incorrect areas too, or the list gives the answer
  away." Add both to the a11y-check output and its docs.

Player (one runtime: grading is unchanged):
- When at least one region of the current hotspot question has a label, the access tree replaces the
  hotspot slider node with a **group** (`role=group`, named by the question prompt) holding one
  **checkbox per labelled region**, in region order, label = the region's label. New
  `FocusTarget::HotspotChoice(region_id)`; the old `FocusTarget::Hotspot` cursor stays for questions with no
  labels (today's behaviour).
- Checking a choice places a marker at the region's centre (use the same input path a click uses, so the
  logic, suspend data and grading see an ordinary marker); unchecking removes the marker that lies inside
  that region (the one placed from the list, or any marker inside it). A choice is shown checked when any
  marker lies inside its region, so mouse-placed markers show too. Respect `markers`: when the limit is
  reached, checking another choice does nothing and announces a new chrome string `markerLimit`
  ("You can mark {n} areas. Uncheck one first."). Locked/answered questions: choices are disabled
  (`aria-disabled`), as other answered controls.
- Confirm the centre of an ellipse/rectangle region is inside it (it is) and note in the spec that a centre
  inside an overlapping incorrect region still grades as the existing hotspot rule says.
- Canvas focus ring: while a `HotspotChoice` is focused, draw the focus ring around the whole hotspot image
  (not the region), so a sighted keyboard user is not shown where the areas are.
- Spec: `docs/spec/triggers.md` hotspot section ("Screen-reader choices"), `docs/spec/course-model.md`
  (region `label`).

Editor:
- In the Question panel's hotspot region rows, add a text field "Screen-reader label" (`tl!`, tooltip
  "What a screen-reader user hears for this area. Label some incorrect areas too.") wired to
  `question.update_region`. Update `docs/ui/` tables and `feature-parity.md`.

Tests: model round trip (no `label` key when empty); command + undo; audit rules (none / only correct /
mixed); access tree (group + checkboxes only when labelled; checked from marker position; slider kept when
unlabelled); focus (checking places a marker at the centre; unchecking removes it; limit announcement);
logic grading end to end through the list with `require_all_regions` true and false; DOM-layer test.

## S2 — Questions speak: grouped choices, drop and return, the result after Submit (items 2, 3, 6)

- **Grouped choices (item 3):** multiple choice, true/false and multiple response choices are wrapped in a
  group labelled by the prompt (`role=radiogroup` for single-answer, `role=group` for multiple response; the
  prompt node gets an id and the group `aria-labelledby` it). Radios in one question share one `name`.
  Change the DOM mirror's `parent_element` so choice nodes nest inside their group (as rows nest in tables).
  One Tab stop for a radio group **only if** the focus manager can do it without changing what a sighted
  keyboard user does on the canvas today; otherwise keep today's Tab order and say so in the report. Keep
  today's arrow-key behaviour (it already moves between choices).
- **Drop and return (item 2):** make the drop announced. Today `drag_announcement` misses it because during
  the snap animation one frame has the item released with no target in its label. Fix the cause (the
  released item's label should carry where it landed — `player.state().drops` — from the first released
  frame), not by special-casing timing. When `return_if_wrong` sends an item back, announce a new chrome
  string `itemReturned` ("{item} went back"). Also: after a drop, the live region must no longer read
  "Picked up …".
- **Result after Submit (item 6):** when a question is graded (the logic's question-answered effect), the
  live region announces the result first using new chrome strings `answerCorrect` ("Correct"),
  `answerIncorrect` ("Incorrect"), `answerTryAgain` ("Incorrect. Try again.") and, for survey kinds that are
  always recorded, nothing extra. If the newly shown layer has text, it follows in the same announcement
  ("Incorrect. Try again. <layer text>"), not as a second competing message.
- Spec and tests for each (access-tree announcement tests driven by real player inputs, DOM-layer test for
  nesting and `name`).

## S3 — Media and labels (items 4, 5)

- **Video and audio (item 5):** `content_node` reads Audio and Video objects (unless decorative): role image-like
  node (`role=img` on the DOM side, or a text node — pick what the existing image path uses), label = the
  author's `description`, else the chrome string `video` ("Video") / `audio` ("Audio"). Do not read the
  file name or object id.
- **No internal ids as names (item 4):** clickable objects (and any node whose label falls back to `object.id`)
  fall back to a role word chrome string (`video`, `audio`, `image` "Image", `shape` "Shape", `button`
  "Button", …) instead of the id. Search `access.rs` for every `object.id.clone()` label fallback (for example
  the drag item label) and replace it.
- **Audit (item 4):** extend the `control-name` rule to clickable objects of any kind (an object with a click
  trigger, or in the focus list) that would be read by a role word only, and to videos/audio without a
  description when they are clickable.
- Tests: access tree labels; audit cases.

## S4 — Focus and ARIA polish (items 7–12)

- **Start gate (7):** after Play, move focus to the first slide's heading (give the heading `tabindex=-1` in
  the DOM mirror) so a screen reader starts at the slide, not `<body>`. Keyboard Tab then continues from there.
- **Outline tabs and locked items (8):** drawer tabs sit in a `role=tablist` parent and keep only
  `aria-selected` (drop `aria-pressed` on tabs). Locked slides and the locked Continue/Next use
  `aria-disabled="true"` (drop `aria-description="locked"`; keep the visible look). The current slide row in
  the outline gets `aria-current="page"`.
- **Hints (9):** replace `aria-description` with `aria-describedby` pointing at a hidden text element the layer
  owns (one per node with a hint; reconciled like other children; visually hidden, not `display:none`).
- **Seek and volume (10):** give them `aria-valuemin`, `aria-valuemax`, `aria-valuenow` (and keep
  `aria-valuetext`).
- **One frame late (11):** find why the DOM layer reflects a key press one key late (the access tree is built
  before the input is applied, or the layer syncs before the frame's state update). Fix if it is a small
  ordering change in `app.rs`/`a11y.rs`; otherwise write down the cause in the report and leave it.
- **Timed slides (12):** new audit warning `timed-advance` for a slide that moves on by itself at the end of
  its timeline with no pause, Continue or Next the learner can use (WCAG 2.2.1), and for a timer object that
  ends the slide or course with no way to extend or pause it. Confirm what "moves on by itself" is in the
  model first (an end-of-timeline jump trigger); keep false positives low.
- Spec where behaviour changes (focus after the gate, announcements); tests for each.

## S5 — Editor: names for unnamed custom controls (item 13, small part only)

- Give accessible names (`widget_info` with a role and the visible text or tooltip) to the custom-painted
  clickable areas the review lists: icon picker tiles (`icon_ui.rs`, name = icon name), media library tiles,
  course map nodes, font picker rows, variables, triggers, focus order rows, status bar pills, course
  settings, plus any others found by searching `crates/ui-egui/src` for `Sense::click` without
  `widget_info`. Each name through `tl!` where it is fixed text; data names (icon, file, slide) as is.
- Extend the UI sweep (`uiux_sweep_tests.rs` / `test_harness.rs` missing-accessible-name check) so these
  surfaces are covered and stay named.
- Not in scope: keyboard selection of objects on the canvas itself.

## Report

Per step and item: done / partly / skipped with the reason; the new chrome strings; the audit rules added;
for S2 whether the one-Tab-stop change was made; for S4 item 11 the cause found.
