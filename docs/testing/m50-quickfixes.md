# M50 quick fixes: the full list

Found by five read-only review agents on 2026-11-28 (spot-checked against the code). Line numbers are from main at a7a213a and may drift; find the code by function name. Before fixing each item, confirm it is real; if it is not, say so in the report and skip it.

## Editor (step 1)

1. **Fix unreachable single-object resize snapping & anchor-drift bug** (`crates/ui-egui/src/canvas.rs:5223, 5305, 5335-5440`)
   - In `process_active_drag`, `is_move` (line 5223) means "pointer moved past the 3 px deadzone" (`delta.length() >= 3.0`), not "operation is a Move". At line 5335, `if is_move { ... } else if is_resize && drag.frames.len() == 1 && !shift_held { ... }` routes every resize drag past 3 px into the **move-snap** branch (shifting the entire frame—including its fixed anchor edge!—and running equal-spacing fallback during a resize), while making the dedicated single-object resize-snap branch (lines 5375–5440) completely dead code (`resize_bbox` is always `None` when `!is_move`). Fixing the condition to `if is_move && !is_resize` / `else if is_move && is_resize && drag.frames.len() == 1 && !shift_held` fixes both bugs in two lines.

2. **Fix invisible teal-on-teal lock badge on locked objects** (`crates/ui-egui/src/canvas.rs:7892-7905`, `crates/render/src/design.rs:57-97`)
   - In `draw_handles_and_outline`, locked objects paint a `16×16` marker filled with `accent_color` (`p.accent`, `#0B7F72`) and draw `Icon::Lock` on top in `p.accent_text` (`#08695F` in light mode)—dark teal on dark teal (~1.3:1 contrast, nearly invisible). Switching the icon foreground to `Color32::WHITE` (matching `file_page::ON_ACCENT`) makes locked state instantly legible in both light and dark modes.

3. **Fix stale, unlocalized first-run coach marks & `Rect::NOTHING` anchor bug** (`crates/ui-egui/src/coach.rs:37-127`, `crates/ui-egui/src/lib.rs:5764-5772`)
   - Coach Step 2 still says `"Add text, shapes, media, buttons and questions."` pointing at the center of the top bar—written for the legacy flat toolbar, whereas in the default M38 ribbon the Home tab's center holds Font/Paragraph controls (Insert items live on the Insert tab). In addition, `coach.rs` hardcodes English strings instead of using `tl!`, and `lib.rs:5769-5771` passes `Rect::NOTHING` (`±∞`) whenever the Slides or Inspector dock panel is closed, feeding infinities into `target_pos` before clamping.

4. **Show the actual Undo / Redo step name in Quick Access Toolbar tooltips** (`crates/ui-egui/src/ribbon/mod.rs:805-820`)
   - `quick_access_toolbar` passes static `"Undo (⌘Z)"` and `"Redo (⌘Y)"` to `icon_button_enabled`, even though `Session::undo_names()` / `redo_names()` (`crates/engine/src/lib.rs`) already store descriptive step names and `icon_button_enabled_reason` (`crates/ui-egui/src/widgets.rs`) already renders disabled reasons. Displaying `"Undo Move object (⌘Z)"` or `"Nothing to undo"` immediately improves confidence on every hover.

5. **Clean up five small copy, preference, and shortcut rough edges**
   - **Raw jargon in Timer inspector:** `crates/ui-egui/src/properties.rs:8287` renders `inspector_row(ui, "Valign", ...)` — replace with `tl!("Vertical align")` (or `tl!("Align")`).
   - **No-Colon Rule slip:** `crates/ui-egui/src/canvas.rs:2052` uses `tl!("Base slide:")`, breaking `DESIGN.md`'s No Colon Rule — change to `tl!("Base slide")`.
   - **Preferences "Custom" slide size `+1 px` hack:** `crates/ui-egui/src/preferences.rs:203-205` mutates width by `saturating_add(1)` just to deselect the matching preset when clicking `"Custom"` — track an explicit UI mode or focus the Width input instead of changing `1280` to `1281`.
   - **Stale web tooltip on Start page:** `crates/ui-egui/src/welcome.rs:668` still says `"Opening and saving files is desktop-only in this version"` even though browser open/save/publish landed in M25.
   - **Incomplete & unlocalized Shortcuts dialog:** `crates/ui-egui/src/shortcuts.rs:326-433` omits several real implemented shortcuts (`Ctrl+F1` collapse ribbon, `Ctrl+Alt+C/V` Format Painter, `F2` rename, `Space+drag` pan, `Alt+drag` duplicate, `Cmd/Ctrl+drag` suspend snap, `C` cue point) and skips `tl!`. (Side note for doc hygiene: `DESIGN.md` still specifies Signal Blue `#0A6CFF` while `crates/render/src/design.rs` uses Teal `#0B7F72`.)

## Triggers, states, variables (step 2)

1. **Disabled triggers still draw arrows and fake reachability in Course Map**
   - **Where:** `crates/course/src/course_map.rs:117-151` (`course_map`).
   - **Issue:** The loop `for trigger in triggers` never checks `if trigger.disabled { continue; }`. Disabling a `jump_to_slide` or `lightbox_slide` trigger still draws a live arrow in Course Map and hides the `unreachable` warning on the target slide—contradicting `docs/spec/triggers.md:63` ("A trigger with `disabled: true` never fires").
   - **Fix:** Skip `trigger.disabled` in `course_map()` (and add a unit test in `course_map.rs`).

2. **Selecting an object breaks Up/Down trigger reordering and scrambles row numbers (plus missing tooltips on truncated rows)**
   - **Where:** `crates/ui-egui/src/triggers.rs:1939-1944`, `L2009-2030`, and `L2149-2171` (`show_triggers_tab`).
   - **Issue:** When `Group by object` is off and an object is selected, `visible.sort_by_key` hoists that object's triggers to the top while still printing original execution numbers (`5., 1., 2., 3.`), and `row_neighbors` (`same_bucket`) blocks moving triggers across the selected/unselected boundary. If an object has a single trigger at position 5 of 10, **both** its Move Up and Move Down buttons are disabled ("Already at the top" / "Already at the bottom") while it is selected! Separately, long trigger sentences truncate with `…` (`L2154`, `L2167`) with no `.on_hover_text(&desc)` tooltip.
   - **Fix:** Preserve true execution order when `Group by object` is off (the panel already highlights `Own`/`Related` rows with an accent bar and auto-scrolls to the first match, `L1967-2104`), restore full Up/Down movement, and attach `.on_hover_text(&desc)` to truncated rows.

3. **Trigger descriptions show raw IDs instead of human titles/names, and confusing labels in the Trigger UI**
   - **Where:** `crates/ui-egui/src/triggers.rs:226-234`, `L308-310`, `L377-379`, `L1862`, `L2967`, `L3772`.
   - **Issue:** `describe_action` prints `"Jump to slide slide_3"`, `"Jump to scene scene_2"`, and `"Show slide slide_4 in a lightbox"` instead of slide/scene titles (`slide_label(course, ...)` already exists at `L193`); `describe_event` prints raw video cue IDs (`"cue cue_1 is reached"`) instead of `Cue.name`. In the same file, the empty state when editing a layer still says `"No triggers on this slide yet"` (`L1862`), and boolean checkboxes in `SetVariable` (`L2967`) and `Compare` (`L3772`) always read `"true / false"` regardless of whether they are checked.
   - **Fix:** Pass `&Course` into `describe` / `describe_action` to show slide/scene titles and look up `Cue.name`; change empty-state text to `"No triggers on this layer yet"` when a layer is focused; label boolean checkboxes dynamically (`"True"` / `"False"`).

4. **Media and marker trigger dropdowns list invalid objects, while `Timer.<id>.Remaining` is missing from variable pickers**
   - **Where:** `crates/ui-egui/src/triggers.rs:1073`, `L2943-2961`, `L2980-3002`, `L3161-3188`, `L3295-3305`, `L3348-3372`, `L3638-3653`.
   - **Issue:** `PlayMedia`/`PauseMedia`/`StopMedia` and `MediaEnds` list *every* object on the slide (shapes, text boxes, buttons) and default `media_object` to `first_obj_id` (`L1073`), so picking "Play media" and clicking OK immediately fails validation (`validate.rs:4132`). Likewise `MarkerOpened`/`MarkerClosed` list non-marker objects. Conversely, `VariableChanges`, `SetVariable` source variable, and `ConditionNode::Compare` never list `Timer.<id>.Remaining` variables from timers on the slide, even though `validate.rs:3988, 4183` and `docs/spec/triggers.md:274-280` explicitly support them.
   - **Fix:** Filter media pickers to `Audio | Video | Lottie` (plus `Background audio`), filter marker pickers to `ObjectKind::Marker`, default `media_object` to the first media object, and append active slide `Timer.<id>.Remaining` entries to variable/condition pickers.

5. **`object.rename_state` breaks on interactive button groups, Variables `+ Add` wipes invalid input, and Check Course trigger links don't open the Triggers tab**
   - **Where:** `crates/engine/src/commands/object_states.rs:459-467`, `crates/ui-egui/src/states.rs:210-242`, `crates/ui-egui/src/variables.rs:130-162`, `crates/ui-egui/src/status.rs:510-526`.
   - **Issue:** (a) When renaming a state on a member of an interactive group, `rewrite_state_in_triggers` only matches `object == oid` and misses triggers/initial_state referencing the group's ID, causing `keep_valid` to fail (and `state_delete_blocker` misses group triggers the same way). (b) In `variables.rs`, `name_valid` doesn't check `[A-Za-z0-9_-]` (`validate.rs:193`), so typing a space lets you click `+ Add`, clears `new_name` and `new_val_text` immediately (`L158-161`), and then fails in the engine. (c) Clicking a trigger warning in "Check course" selects the slide/layer but never opens the Triggers panel (`status.rs:510-526`).
   - **Fix:** Update `object_rename_state` and `state_delete_blocker` to check owning interactive groups; validate `[A-Za-z0-9_-]` in `variables.rs` before enabling `+ Add` (and only clear on success); call `request_bottom_tab(editor, BottomTab::Triggers)` when `path` contains `"/triggers/"`.

## Learner player (step 3)

1. **Fix misleading `Play (Space)` / `Pause (Space)` tooltips (Space does not toggle play/pause):**
   - `crates/course/src/model.rs:23-24` defines `("playTooltip", "Play (Space)")` and `("pauseTooltip", "Pause (Space)")`, yet `crates/render/src/player_frame.rs:971-1079` (`handle_keyboard`) never handles `Space`—it only handles `ArrowLeft`, `ArrowRight`, `M`, `Escape`, and `C` (and `docs/spec/triggers.md:794` notes `Space` only works *when Play/Pause already has keyboard focus*). Pressing `Space` on a slide actually reveals keyboard focus or activates a slide button instead of pausing. Fix: either update the tooltips to `"Play"` / `"Pause"` (or bind a dedicated non-conflicting shortcut like `K` / global `Space` when nothing interactive is focused and no `key_pressed` trigger listens for `space`).

2. **Preserve active captions when audio or video is paused:**
   - `crates/playback/src/lib.rs:2232-2236` (`WebBackend::position_ms`) and `crates/playback/src/lib.rs:1738-1741` (`RodioBackend::position_ms`) return `None` whenever a track is paused (`if track.element.paused() { return None; }`), and `crates/render/src/media_driver.rs:625-630` (`caption_frame`) skips any object where `!player.is_media_playing(&object.id)`. As a result, a learner who pauses narration specifically to finish reading a caption watches the caption vanish immediately. Returning the paused track's current timestamp while `player.player_paused()` (or `PausedAtCue`) fixes this cleanly in a few lines.

3. **Fix three silent screen-reader bugs in `AccessLayer` and `AccessTree`:**
   - **Glossary definitions wiped out immediately:** `crates/render/src/access.rs:2002-2016` puts an open glossary term's definition in `node.value` with `hint: None`; `apps/coursecraft-player/src/a11y.rs:712-716` writes it to `aria-description`, and then `a11y.rs:845-852` immediately runs `match &node.hint { None => element.remove_attribute("aria-description") }`, deleting the definition on every frame.
   - **Dropped button/choice states and review marks:** `apps/coursecraft-player/src/a11y.rs:696-700, 762-767` ignores `node.value` on `Button`, `Radio`, and `Checkbox`, and ignores `node.checked` on `Button`—silently hiding Speed values (`access.rs:1903`), `"locked"` on Next/Outline rows (`access.rs:1892, 1960`), `"selected"` states on selectable objects/groups (`access.rs:1427, 1524`), and Answer Review `"Correct"` / `"Incorrect"` / `"Correct answer"` marks (`access.rs:1557, 1755`).
   - **Play/Pause announces `"not pressed"`:** `crates/render/src/access.rs:1802` hardcodes `pressed: Some(false)` on `ChromeButton::PlayPause` while already swapping its label between `"Play"` and `"Pause"`, causing screen readers to announce `"Pause, toggle button, not pressed"`. Changing `pressed` to `None` fixes it immediately.

4. **Make "Start over" reachable on the `ended` screen (matching the spec):**
   - `docs/spec/triggers.md:804` states *"the ended card's Restart control behaves as before"*, yet `crates/render/src/player_frame.rs:2767-2829` (`draw_ended`) draws no Restart button at all. The only `StartOver` button lives inside `draw_menu_tab` (`player_frame.rs:3166-3207`), which becomes unreachable once `self.ended == true` because `player_frame.rs:524` hides the control strip and drawer. Rendering the `Start over` button directly on the ended card when `self.can_restart` is true closes both the spec mismatch and the dead-end UX on standalone web courses.

5. **Fix accent-contrast bugs in player chrome and remove the boot background flash:**
   - `crates/render/src/player_frame.rs:2109` (open Speed button label) and `player_frame.rs:2755` (Start Gate Play triangle) hardcode `Color32::WHITE` on the course `accent` color instead of `contrasting_fg(accent)` (unlike Next/Captions/Speed popup items), making the Play icon and Speed text unreadable on yellow, lime, or pastel brand accents. Similarly, `player_frame.rs:3124` paints raw `accent` for visited checkmarks directly onto dark `DRAWER_BG` (`#2F2F33`), disappearing on dark navy/forest accents.
   - `apps/coursecraft-player/index.html:10, 20` (and `crates/render/src/view.rs:1039`) use `#202124` while `PLAYER_GROUND` (`crates/render/src/design.rs:399`) is `#0E0E10`, creating a visible dark-grey-to-near-black flash when the player hands off from the HTML loader to the canvas. Unifying on `#0E0E10` (or the course's player ground) eliminates the flash in two lines.

## Quizzes and publishing (step 4)

1. **Unblock inserting a Results slide in Question-Bank-only courses (`crates/engine/src/commands/slide.rs:2555`)**
   - `results_insert` currently checks `if !s.course.slides().any(|slide| slide.question.is_some())`, ignoring `slide.draw` and `course.banks`, so any author who builds a quiz via CSV import + a Question Bank draw slide gets blocked with `"the course has no question to report"`. Meanwhile `Course::has_graded_questions()` (`crates/course/src/lib.rs:449`) already inspects both scene questions and drawn banks—using it (or checking both scene questions and non-empty draws) fixes the bug in one line.

2. **Stop hardcoding `"Passing score: 80%"` on Results slides (`crates/engine/src/commands/slide.rs:2474`)**
   - `build_results_slide` inserts `format!("Passing score: {passing_percent}%")` as static literal text. If an author later edits `Passing score` in Course Settings (`course.set_quiz`), the runtime grades against the new threshold while the Results slide still tells learners `"Passing score: 80%"`. Exposing a read-only `%Quiz.PassingPercent%` built-in variable (`crates/course/src/model.rs:308`, `crates/logic/src/lib.rs:1957`) and inserting `"Passing score: %Quiz.PassingPercent%%"` keeps it permanently accurate.

3. **Respect `course.language` in xAPI statements, `cmi5.xml`, and `tincan.xml` (`crates/xapi/src/statements.rs:69,206,224`, `crates/xapi/src/package.rs:62,66,79,83,107-109`)**
   - Even after translating a course and setting `course.language` (e.g., `fr`, `de-DE`, `es-MX`), every generated `cmi5.xml`, `tincan.xml`, and xAPI statement (`description`, `name`, verb `display`) hardcodes `"en-US"`. Threading `course.language.as_deref().unwrap_or("en-US")` into activity/manifest names and descriptions fixes LRS metadata for all non-English courses.

4. **Honor `trigger.disabled` in the Question panel's Submit check and in Course Map reachability (`crates/ui-egui/src/question.rs:465`, `crates/course/src/course_map.rs:117,206-217`)**
   - `crates/ui-egui/src/question.rs:465` checks `.filter(|t| t.action == Action::SubmitQuestion)` without `!t.disabled` (unlike `crates/course/src/validate.rs:4943`), so disabling a Submit trigger silently suppresses the Question panel's warning even though the question is ungradable. Similarly, `crates/course/src/course_map.rs:117` draws navigation edges for disabled triggers, and lines `206-217` mark a slide reachable purely by `in-degree > 0` instead of a quick BFS from entry slides (missing isolated 2-slide loops). While touching `question.rs:512,565` and `crates/ui-egui/src/course_settings.rs:426`, capitalize the lowercase warning banners (`"no control on this slide..."`, `"this course never reports..."`).

5. **Clean up raw internal leakage and missing question coverage in Check Course & AI Translate (`crates/course/src/audit.rs:467,534-541`, `crates/ui-egui/src/status.rs:429`, `crates/ui-egui/src/translate_ai.rs:539`)**
   - `crates/course/src/audit.rs:467` shows desktop authors an internal engine command ID: `` "Add a WebVTT captions file with `object.set_captions`." ``—replace with plain-English UI guidance (and keep CLI hint only in CLI output).
   - `crates/course/src/audit.rs:534-541` (`check_question_text`) returns early after `MultipleChoice` / `MultipleResponse` / `TrueFalse`, skipping contrast checks for `Sequence`, `Matching`, `Likert`, `FillIn`, `ShortAnswer`, `Essay`, and `DragDrop` choices/labels.
   - `crates/ui-egui/src/status.rs:429` displays raw JSON pointers like `/scenes/0/slides/2/question — ...` in Check Course instead of resolving them to readable slide/object titles.
   - `crates/ui-egui/src/translate_ai.rs:539` still displays the stale disclaimer `"The bundled font is Latin only; non-Latin scripts aren't drawn yet."`, even though `script_unsupported` (`crates/course/src/model.rs:184`) already allows Greek and Cyrillic and courses can now embed custom/system fonts (`course.add_font`, `auto_embed_fonts`).

## Content and media (step 5)

1. **Right-clicking a timeline cue marker silently deletes it (and all triggers wired to it):**
   In `crates/ui-egui/src/timeline.rs:2189-2199` (video cues → `video.remove_cue`) and `crates/ui-egui/src/timeline.rs:3320-3330` (slide/layer cues → `slide.remove_cue`), a secondary click immediately deletes the cue with no confirmation or context menu, and the tooltip doesn't warn about it. Replace silent deletion with a standard context menu (*Jump to cue*, *Rename*, *Delete cue*).
2. **"Re-record" in Record Narration leaves preview audio playing aloud (and "Use recording" re-encodes WAV twice):**
   In `crates/ui-egui/src/record_narration.rs:314-320`, clicking **Re-record** clears `state.take`, `state.wav`, and `state.playing = false` without calling `stop_take_playback(editor)` (`player.stop_all()`), so the previous take keeps playing out loud over the next recording attempt. Also, `use_take` (`crates/ui-egui/src/record_narration.rs:392`) re-runs `encode_wav(&downmix_to_mono(&take))` instead of reusing the WAV bytes already encoded in `stop_take` (line `335`).
3. **"Reset to style" in the Text Style menu does not clear inline run overrides:**
   In `crates/ui-egui/src/text_styles_ui.rs:161-167`, clicking **Reset to style** dispatches `text_style.apply` without `"clear_overrides": true`, while `text_style_apply` (`crates/engine/src/commands/styles.rs:443`) defaults `clear_overrides` to `false`. Any bold, italic, size, or color override on text runs remains after resetting.
4. **AI Speech & Captions dialogs have a false ElevenLabs hint, no Regenerate button, and `%` false positives:**
   - `crates/ui-egui/src/audio_ai.rs:428-431` (`show_captions_window`) tells Agent-configured users `"Captions need an API endpoint or ElevenLabs"`, even though ElevenLabs is only wired for speech synthesis (`crates/ai/src/elevenlabs.rs` has no transcription endpoint).
   - `crates/ui-egui/src/audio_ai.rs:718-803` (`show_speech_window` in `AudioPhase::Ready`) keeps the script `TextEdit` editable but offers only **Play**, **Add to slide**, and **Close**—editing a typo gives no **Regenerate** button without closing the dialog.
   - `crates/ui-egui/src/audio_ai.rs:1230-1244` (`has_variable_reference`) uses a custom `%...%` scan that falsely flags text like `"50%/50%"` instead of sharing `coursecraft_course::variable_reference_spans`.
5. **Markdown outline bullets emit literal `"• "` characters, and Media Library stretches thumbnails & misclassifies `.ttc`/`.otc` fonts:**
   - `crates/engine/src/commands/slide.rs:1490-1497` (`outline_slide`) prepends literal `"• "` strings instead of creating real `ListKind::Bullet` paragraphs, breaking bullet indentation, `ByParagraph` animations, and accessibility output.
   - `crates/ui-egui/src/media_library.rs:619-624` (`paint_thumbnail`) stretches every image thumbnail into a 40×40 square ignoring aspect ratio; `kind_for` (`crates/ui-egui/src/media_library.rs:648`) omits `"ttc" | "otc"` from `MediaKindFilter::Fonts` (putting supported font collections under `Other`); and `insert_on_slide` (`crates/ui-egui/src/media_library.rs:518-525`) inserts Audio/Video without calling `media_fit_step` to fit the slide duration.
