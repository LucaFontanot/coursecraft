# M69 base plan: close the open review items (bugs, accessibility, UI/UX, performance)

Author: Claude (lead). Base: `main` at 0.8.5 (`a76caa2`). Branch: `m69-open-items`, worktree
`.claude/worktrees/m69`. This is the **base plan**. Neon (xhigh) turns it into the detailed plan
`docs/testing/m69-plan.md` (steps, files, functions, tests), after confirming each item in the code.

Sources (copied into this worktree, not committed):
- `docs/bug-hunt/2026-12-01-open-items-0.8.1.md` (older open items; line numbers are for 0.8.1)
- `docs/bug-hunt/2026-12-01-ui-ux-review-0.8.2.md` and `docs/bug-hunt/2026-12-01-neon-uiux-0.8.2.md`
- A check on 2026-12-02 against 0.8.5 confirmed every item below is STILL OPEN or PARTLY FIXED.
  Current file:line evidence is given where known; confirm it again before coding.

## Out of scope (owner decisions, 2026-12-02)

- Feature gaps (quiz time limit, captions, shortcut editor, masters, …): they stay in the roadmap.
- Refactors from the 0.4.4 review (Modal enum, visitors, `xtask lints`, Clock trait, seeded
  registry test, `tests.rs` split, typed IDs): not in this run.
- Items that need the running app or the egui / craft-ui source to verify (painter text clipping,
  checkbox/radio/collapsing cursor in the egui fork, dialog footer jump, raw ComboBox / colons /
  heading styles, resizable dialog max widths, craft-ui dock tab pointer).
- The old toolbar tooltip residual (not specified).

## Owner decisions to apply

- **Escape in inline text edit keeps the typed text** and ends the edit (one undo step), instead of
  discarding it (`canvas/inline_edit.rs` ~2387 `cancel_inline_edit`). Update `docs/ui/` and the tests.
- **Lead proposals (Neon may challenge with reasons; the lead decides):**
  - N118(c): while a layer prevents clicks on the base layer, question choices on the base layer do
    not respond either (same rule as other base objects). Write it in `docs/spec/triggers.md`.
  - N3: lightbox entry gets the same Safe Resume outcome-layer block as `enter_slide_inner`; make
    `triggers.md` say one rule for both.
  - N36(c): a partly clipped overlay is clipped, not hidden (show the visible part). If this is a
    large change, Neon says so and it moves out of scope.

## Global rules (from AGENTS.md / CLAUDE.md)

- Never crash: no `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!` in non-test code. Hostile input.
- Every user-facing string through `tl!`. Never break wasm (`cargo xtask wasm`). Layering
  (`cargo xtask layers`). One runtime (`coursecraft-logic`).
- A runtime change updates `docs/spec/triggers.md` in the same step. A UI change updates
  `docs/ui/` (`ribbon.md` / `contextual-tabs.md` / `shell-panels-dialogs.md`, `feature-parity.md`
  with its counts) in the same step. A `course.json` change updates `docs/spec/course-model.md`.
- Each step adds tests that fail without it. Existing tests change only with a reason in the report.
- No new dependencies unless already in `Cargo.lock`. `cargo xtask ci` passes after every step
  (on Windows the story-catalog/story-model checks fail on CRLF checkouts only; that is known).
- One commit per step on `m69-open-items`. Do not push. Do not touch `main`.
- `CHANGELOG.md`: lines under a new `## Unreleased` section, plain words.

## Groups (Neon orders and splits them into steps; ~10–16 steps expected)

### A. Save, files and verify
1. 0.4.2 R2: Save keeps media no object refers to (`crates/control/src/host.rs` ~279
   `collect_media_for_save` starts from `snapshot_in_memory()`). Prune on save; never delete a file
   a course object, master, bank, state, resource or font refers to.
2. 0.4.2 R8: `verify_project_with_limits` (`crates/format/src/lib.rs` ~285) also checks that media
   references resolve; report missing ones as a clear error/warning (decide which; no crash).
3. 0.4.2 R3: trim a state `src` the same way in render (`compose.rs` ~1643) and publish
   (`publish/src/lib.rs` ~396) as validate does.
4. 0.4.2 L7: control-protocol save refuses paths outside the project folder / allowed roots
   (`crates/control/src/dispatch.rs` ~476).
5. Audio read error dropped (`apps/coursecraft/src/desktop_app.rs` ~303 `if let Ok`) → error history.

### B. Glossary and translation
6. 0.4.4 S7 / N2: Replace All that empties one glossary term skips or reports that term; the rest
   of `course.replace` still applies (`engine/src/commands/course.rs` ~739, `validate/mod.rs`
   ~1214; the test at `engine/src/tests.rs` ~11216 asserts the old failure and must change).
7. 0.4.2 N3: a whitespace-only XLIFF target is treated as empty (not applied); errors name the unit
   id (`format/src/xliff.rs` ~97, ~1345, ~1651; `course.rs` ~652).

### C. Slide resize
8. N4 scroll content limit vs frame limit (`engine/src/slide_size.rs` ~332, `model/objects.rs`
   ~1215); N5 fixed clamps (`slide_size.rs` 71/84/93/117-120/137-143) scale with the size or use the
   model limits; N6 no cumulative rounding drift on repeated resizes; N7 marker body text not fixed at
   14 px (`compose.rs` ~2201); N8 the dialog uses the engine's resize map and its preview draws the
   layers (`ui-egui/src/slide_size_dialog.rs` ~219, ~465); N9 locked ratio recomputes the edited
   side when the dependent side clamps (~594-603).

### D. States, runtime and player
9. 0.4.0 3.10: `object_delete_state` refuses master states; `object_state_add_extra` checks the
   `extra.id` is unique; `object_update_state` checks the state (`object_states.rs` ~135-158,
   ~368-386, ~582).
10. 0.4.0 3.12a: the button label uses state text runs, not only `state_overrides.text`
    (`compose.rs` ~1962).
11. 0.4.2 L8: `position_in_expanded` (`logic/src/draw.rs` ~76-104) counts over the preview subset.
12. N118(c), N3, N36(c): as decided above.
13. 0.4.0 3.6: web player saves on `visibilitychange` (hidden), as well as `pagehide`
    (`apps/coursecraft-player/src/web_resume.rs`).
14. 0.4.0 3.7a: `with_lms_status` is not overwritten in `start` (`crates/lms/src/bridge.rs` ~504,
    ~550).
15. 0.4.0 3.5 / 3.7d / 3.7e (LTI, `apps/coursecraft-lti`): Origin compare with default-port
    normalisation and a defined rule for a missing Origin (follow the LTI 1.3 spec; explain);
    AGS token cache keyed by platform/issuer + client + scopes; clear the state cookie after launch.
16. Test 0.4.0 3.7f: resume while a lightbox is open returns to the base slide (`suspend.rs` ~427,
    `suspend/v2.rs` ~281).

### E. Accessibility
17. 0.4.2 L5: validation (or the a11y audit, if that is the right home) warns about a decorative
    object that has triggers; focus order stays as is.
18. N114: RadioGroup objects expose child radio elements in the web player a11y tree
    (`player/src/a11y.rs` ~760, ~875), like M67's `ChoiceRadioGroup`.
19. N117(b): link focus ring follows rotation and flips (`focus.rs` ~2494, `link_group_rect`).
20. N117(e): links on text with no trigger follow focus order (`render/src/access.rs` ~858).
21. N109: Properties strings through `tl!` (`properties/media.rs` ~109, `inputs.rs` ~243/~763,
    `mod.rs` ~1760/~3683-3729/~4512), plus `record_narration.rs` ~272-285, "+ Add state"
    (`states.rs`).

### F. Editor UI (menus, web, wording)
22. 0.4.0 4.4: Settings menu items open their tab (`menu.rs` ~2071); Open recent row works or is
    hidden where it cannot (`menu.rs` ~702); the old toolbar shows Publish on web (`toolbar.rs` ~519);
    old toolbar label "Paint" → the ribbon's name (`toolbar.rs` ~588).
23. 0.4.2 R6: a New course shortcut that works on web (browser takes Ctrl+N), plus a menu entry.
24. 0.4.0 4.6: web save shows a one-time "this download is your only copy" notice; web autosave to
    IndexedDB (if this is large, Neon splits it into its own step).
25. Web: theme preference in sync at start (`wasm_app.rs` ~28-31, ~161; `lib.rs` ~769); CSV import,
    Quit and Connect AI agent hidden or disabled with a reason on web (`menu.rs` ~823, ~906, ~1116).
26. M39 A5: a larger symbol picker set (`insert_text.rs` ~76-89): arrows, check marks, maths,
    currency, punctuation; keep it a plain list.
27. Escape in inline edit keeps the text (owner decision).
28. `docs/testing/m31-report.md` ~34-36: remove "_pending driver run_".

### G. UI/UX polish (from the 0.8.2 review, still open or partly fixed)
29. Pressed state contrast: `text_secondary` on `pressed` ≥4.5:1 in both themes (dark 3.72, light
    3.95 today) and `text_secondary` on `hover_raised` (dark 4.02); add the test. `danger` on pressed.
30. `quiet_primary_button` and `destructive_action_button` (`lib.rs` ~700-718) get hover/pressed
    fills; `.fill(TRANSPARENT)` buttons (question.rs, variables.rs, inline_edit.rs, overlays.rs ~186)
    get visible hover. Plain "Delete" buttons use the destructive style (danger on hover):
    layers.rs ~896, media_library.rs ~216/~495, menu.rs ~1932, slides.rs ~1004/~1638/~2577/~2783,
    states.rs ~1044, text_styles_ui.rs ~243, version_history.rs ~123.
31. Cursors: Grab on hover over draggable slide, map and layer rows; table border hover cursor
    (`table_border_hit` in hover, `drag_handles.rs` ~1260).
32. Hover fill on scene and bank headers (`slides.rs` ~1899, ~2433; `course_map.rs` ~220), media
    library rows (~350), map thumbnails (`course_map.rs` ~417).
33. Dock tabs in light mode (active tab lighter than the strip, like normal tabs) (`dock.rs` ~434).
34. Inspector overflow: media URL error, trim and timer rows fit the 170 px control column
    (`properties/media.rs` ~504, `inputs.rs` ~594-661, `mod.rs` 5587-5945 in 0.8.2 numbering).
35. Disabled reasons: Outline says the real reason when it has no slides (`outline.rs` ~186, ~208);
    icon dialog says the state-lock reason (`icon_ui.rs` ~304).
36. Empty states: filtered variables list, spell suggestions (`spell_check.rs` ~830), effect log,
    map (check each).
37. Units: one unit for durations across layer settings, transitions, motion paths, timeline and
    Animate (`properties/slide.rs` ~626/~949/~1148, `layers.rs` ~1172). Propose seconds with one
    decimal, as the timeline shows; storage stays ms.
38. Selected state shown on Flip H/V (`properties/mod.rs` ~4355, ~6335), spell suggestion
    (`spell_check.rs` ~830), zoom presets (`canvas/mod.rs` ~1196), table margins.
39. Wording: "Pasted 1 slide" singular (`clipboard.rs` ~1011); one spelling, "Colour" (check
    `docs/ui/localization.md` for the house rule first); Phosphor icon instead of "×" (`anim_panel.rs`
    ~629); a Close footer on media library, preferences and version history dialogs.
40. Neon-only items: States "Initial" pill differs from the active card (`states.rs` ~949 vs ~829);
    no stray bottom-tab pill in dock mode (`timeline.rs` ~585); validation chip shows its open state
    (`status.rs`); triggers `RowHighlight::Own` reads clearly (`triggers.rs` ~2256); File backstage nav
    pressed state and disabled ink (`file_page.rs` ~218); export banner gets a dismiss × (`export_dialog.rs`
    ~274); "Check for updates" during a check says it is checking (`updates.rs` ~490); invalid variable
    rename shows why (`variables.rs` ~467); eyedropper stops a screenshot per frame and cancels on
    right-click (`eyedropper.rs` ~145-170); Preview caret disabled in Master View (`toolbar.rs` ~514);
    Table Inspector shows no "3 of 3" with no cell (`table_chart.rs` ~61, ~108); media delete toast
    gives the count (`media_library.rs` ~518, `plural()` ~767); `panels::show_floating` min width
    (`panels.rs` ~245).
41. Cleanup: `DESIGN.md` accent values and "blue" wording match the teal palette in `design.rs`;
    remove `IconTone::Accent` if unused.

### H. Performance
42. P1 Ctrl+S: version copy, zip write and verify off the UI thread (`desktop_app.rs` ~606-660),
    with a saving indicator and no double save; P9 autosave clone off the UI thread (~1083) where
    possible.
43. P2: picture decode off the UI thread (`render/src/media.rs` ~1490) with a placeholder.
44. P4: ribbon `refresh_text_state` only when the selection or text changes (`ribbon/mod.rs` ~793).
45. P10: web player builds the a11y tree only when it changed (`player/src/a11y.rs` ~305,
    `app.rs` ~1147).
46. 5.13: serialise player effects only when logging is on (`player/src/app.rs` ~502).
47. 5.5: `fill_item_links` skips text items with no link (`text_layout.rs` ~2017).
48. 5.14: compose does not search hover/down fills twice (`compose.rs` ~1883-1910).
49. Residuals: `layout_videos` no clone/resume per frame and `play_plan()` cached
    (`preview.rs` ~1011-1023); checkerboard drawn with fewer rects (`states.rs` ~537-561).
    Wasm must keep working; threads only on desktop (`cfg`).

## What Neon (xhigh) must return in `docs/testing/m69-plan.md`

- Each item confirmed in the current code (or marked "already fixed / not applicable" with proof).
- Steps S1…Sn: scope, files and functions, the exact change, tests to add, docs to update, risk.
  Group by area so one step touches one area; order low-risk first, performance last.
- Any item that is larger than a fix (for example IndexedDB autosave, P1/P2 threading): mark it
  **[LARGE]** with an estimate and a smaller alternative, so the lead can keep or drop it.
- Your view on the three lead proposals (N118(c), N3, N36(c)) and on item 37 (units).
- Do not write code in the planning phase.
