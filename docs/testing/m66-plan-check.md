# M66 Plan Review (Gemini 4 Neon)

- **Design:** OK with changes
- **S1 — Model and drawing:** OK with changes
- **S2 — Engine commands:** OK with changes
- **S3 — Editor:** OK with changes

---

## Design

### 1. Facts about today's code: Partly right
- Right: `ObjectKind::Button` has `{ label, fill, fill_style }` (`crates/course/src/model/objects.rs:1689`). `Visual::Button` draws 20 px Inter via `crate::font::slide_font` with `button_label_color(effective_fill, slide_bg_rgba)` (`crates/render/src/paint/mod.rs:1289-1313`).
- Wrong or incomplete:
  - `Course::font_families` (`crates/course/src/lib.rs:444-455`) only lists families registered in `course.fonts`. It does not scan slide objects.
  - `crates/ui-egui/src/properties/shape_text.rs:663` is the **Text panel** (`show_text_panel`, `dock::Panel::Text`), not the Format inspector (`crates/ui-egui/src/properties/mod.rs:4816`).
  - `crates/ui-egui/src/text_format.rs:150,164` also blocks inline-edited buttons with `const BUTTON: &str = "Use the Format inspector to format a button's label"`.
  - Unstyled buttons are not clipped to `screen_rect` today (`crates/render/src/paint/mod.rs:1303-1313`), and `Visual::Shape` text is not clipped either (`paint/mod.rs:1483`).

### 2. Completeness and what would break
- `Option<TextStyle>` with `#[serde(default, skip_serializing_if = "Option::is_none")]` is the right shape. Existing courses stay byte-identical and `SCHEMA_VERSION` stays `1` (matching `point_text`, `fill_style`, `insets`, `direction`, and `weight`).
- **Colour materialisation bug on transparent / no-fill buttons:** Design 2 specifies `button_label_color(fill, None)`. In `crates/course/src/audit.rs:838-842`, `button_label_color` returns `WHITE` whenever `fill.a < 255` and `backdrop` is `None`. Meanwhile `paint/mod.rs:1292` passes `slide_bg_rgba` (slide or theme background composited over white), and `audit.rs:412-424` composites `fill` over the measured slide background. On a white slide, a no-fill button (`#00000000`, supported by `properties/mod.rs:4872`) paints dark ink (`#1F1F1F`). Materialising with `backdrop = None` would turn its label invisible white-on-white on the first edit.
- **Font materialisation bug on custom-theme courses:** `TextStyle::default().font` is `"Open Sans"` (`crates/course/src/model/theme.rs:245`), which `resolve_text_runs` (`crates/render/src/compose.rs:727`) maps to `theme.font`. Unstyled `Visual::Button` calls `slide_font` (`paint/mod.rs:1290`), which always draws **Inter**, ignoring `theme.font`. If first edit uses `TextStyle::default()`, a course with a custom `theme.font` will see the button font jump on an unrelated edit like insets.
- **No-break readers:** `crates/logic`, `crates/course/src/logic_guard.rs`, `crates/engine/src/autopilot.rs` (`prove`), `crates/export/src/pages.rs`, `crates/format/src/xliff.rs`, `crates/course/src/strings.rs` (find/replace), `crates/course/src/recolor.rs`, `crates/ui-egui/src/clipboard.rs` (`adapt_to_theme`), `crates/render/src/access.rs`, `crates/render/src/focus.rs`, `crates/render/src/view.rs`, `crates/story`, and `apps/coursecraft-player` (wasm) will keep working without breaking, provided `Visual::Button` keeps `label` as its text source and `style` is preserved by all editors.

### 3. Missing, wrong, or risky items (concrete fixes)
- **Fix the colour and font materialisation rule:** Add one shared helper `button_default_style(fill: &Color, slide_bg: Option<Rgba>) -> TextStyle` (or in `coursecraft-course`). Compute `slide_bg` the same way `paint_items` does (`paint/mod.rs:408-418`: `slide.background` else `theme.background`, composited over white). Set `font: "Inter"`, `size: 20.0`, `color` from `button_label_color(fill_rgba, slide_bg)` (falling back to `#FFFFFF` if `fill` is unparseable), `align: Align::Center`, `valign: VAlign::Middle`, `wrap: true`, `insets: None`, `direction: TextDirection::Horizontal`. Use this same helper in engine materialisation, `text_format::state()`, `properties/shape_text.rs`, `properties/mod.rs`, and `canvas/inline_edit.rs` so every surface shows and commits the exact same resolved colour.
- **Fix Design 3's disabled-control list:**
  - `TextStyle` (`crates/course/src/model/theme.rs:37-83`) has **no `highlight` and no `shadow`** — both exist only on `TextRun` (`objects.rs:2079-2082`). Add **Text Shadow** (`TextOp::Shadow`, Text panel row) and **Highlight** (`TextOp::Highlight`, Text panel row) to the disabled-on-buttons list.
  - `line_spacing`, `line_height` (`Exactly`/`At least`), `space_before`, and `space_after` all live on `Paragraph`, not `TextStyle`. None of them can be stored on `Option<TextStyle>`, so disable all of them unconditionally (remove the "if the label layout cannot honour it cleanly" hedge).
  - Decide explicitly on **Superscript / Subscript (`baseline`)** (`shape_text.rs:1975-2010`, `text.style_range {baseline}`): `TextStyle` has `baseline`, so either support it whole-label or explicitly disable and refuse it.
  - Explicitly list **Change Case** (`TextOp::Case`, `text.change_case`) as supported on buttons (mutates `label` without materialising `style`).
- **States guard (Design 4):** `StateDef` already has `text_style: Option<TextStyle>` (`compose.rs:1636`), and both `shape_text.rs:646` (`route_text_set_to_state`) and `inline_edit.rs:1659` read or write it. Because Design 4 excludes per-state button text styles, `compose.rs`, `inline_edit_text_props`, `show_text_panel`, and `properties/mod.rs` must all ignore/disable per-state text styling on buttons so authors cannot edit a state's `text_style` that never renders.
- **Clipping and flips:** Unstyled buttons do not clip to `screen_rect` today; clipping only styled buttons would make an overflowing label suddenly clip on its first edit. Decide whether to match `Visual::Shape` (no extra frame clip, `paint/mod.rs:1483`) or clip styled buttons cleanly (note `transform_painted_shapes` at `paint/mod.rs:353-370` does handle `inner_clip` via `clip_quad` on rotated items, though clipping to a sharp rect ignores the 6 px corner radius). Also unmirror styled button text when `item.flip_h || item.flip_v` (matching `Visual::Shape` at `paint/mod.rs:1462-1503` and `docs/spec/course-model.md:284`).

---

## S1 — Model and drawing

### 1. Facts about today's code: Partly right
- **Wrong about `Course::font_families`:** `crates/course/src/lib.rs:444-455` only collects `self.fonts`. Do not touch it. Only `collect_object_faces` in `crates/publish/src/lib.rs:1032` needs an `ObjectKind::Button { style: Some(style), .. }` arm (`collect_used_font_faces`, `collect_used_font_weights`, and CLI `needs_system_font_scan` all flow through `collect_object_faces`).
- **Wrong about validation bounds:** S1 says "font name non-empty and ≤ the existing limit, size within the same bounds `Text` uses, insets finite and ≥ 0, clamp like shapes do." Today (`crates/course/src/validate/objects.rs`):
  - `ObjectKind::Text` (lines 1354–1394) and `check_shape_text` (lines 397–412) do **not** check `style.size` or font-name length. Only `ObjectKind::Timer` (`validate/objects.rs:1047`) checks `style.size` (`!is_finite() || <= 0.0 || > 400.0`).
  - `check_font_name` (`crates/course/src/validate/mod.rs:679`) emits a **warning** for empty or unknown fonts and does not enforce `MAX_FONT_FAMILY_CHARS` (that is only on `course.fonts[i].family` in `check_course_fonts`).
  - `check_insets` (`validate/objects.rs:416`) emits an **error** only on non-finite values and a **warning** outside `0.0..=100_000.0`, not an error on negative insets.
  - S1 omitted `style.color.is_valid()` (an error on `Text`, `Shape`, `Timer`, and `Table`).
  - Watch the guard arm at `validate/objects.rs:1348` (`ObjectKind::Shape { fill, .. } | ObjectKind::Button { fill, .. } if !fill.is_valid()`): if `fill` is invalid, line 1525 is skipped. Check `fill.is_valid()` inside the `ObjectKind::Button` arm instead.

### 2. Completeness and what would break
- **Variable substitution (`%var%`) will break if `Visual::Button` duplicates `label` into `ResolvedShapeText`:** `fill_item_variables` (`crates/render/src/compose.rs:3904`) only updates `Visual::Button { label, .. }`. Likewise `hide_edited_text` (`crates/ui-egui/src/canvas/inline_edit.rs:1226`) only calls `label.clear()`, and `item_text` (`crates/render/src/access.rs:2226`) reads `label`.
  - **Fix:** Store `text_style: Option<ResolvedButtonTextStyle>` (resolved font, size, color, bold, weight, italic, underline, strikethrough, baseline, letter_spacing, align, valign, wrap, insets, direction) on `Visual::Button` and build the single `ResolvedTextRun` from `label` in `paint/mod.rs` (or if storing `ResolvedShapeText`, update `fill_item_variables` and `hide_edited_text` too). Keeping `label` as the single text string avoids all drift.
- **Missed: `crates/engine/src/slide_size.rs:269`:** `scale_object` scales `TextStyle` for `Text`, `Shape`, `Path`, `Timer`, `Table`, and `StateDef`, but `ObjectKind::Button` only calls `scale_fill_style`. Add `if let Some(style) = style { scale_text_style(style, m); }`.
- **Missed: `check_button` in `crates/course/src/audit.rs:399-438`:** Hardcodes `size: 20.0, bold: false`. When `style` is `Some(st)`, `check_button` must pass `st.size` (with finite > 0 fallback to `20.0`) and `effective_weight(st.bold, st.weight) >= 600` (not just `st.color`), because WCAG `is_large_text` (`audit.rs:741`) changes the contrast threshold from 4.5:1 to 3:1. Also composite translucent `st.color` over `background` if `foreground.a < 255`.
- **Missed: 5 UI sites that drop `Button.style` on `object.update`:**
  - `crates/ui-egui/src/properties/mod.rs:4860, 4917, 4951, 4981` (Label edit, Fill off, Fill on, Fill colour) and `crates/ui-egui/src/canvas/inline_edit.rs:548` construct `"kind": { "type": "button", "label": ..., "fill": ..., "fill_style": ... }` without `"style"`.
  - Because `properties/mod.rs:4816` is an exhaustive match without `..`, S1 already has to touch it to compile. Fix all 4 sites in `properties/mod.rs` (using `serde_json::to_value(&obj.kind)` like `ObjectKind::Shape` at line 5016) and `inline_edit.rs:548` so editing label or fill never erases `style`.
- **Exhaustive compile updates required in S1:** `ObjectKind::Button` struct literals/matches (~18 places across `course`, `logic`, `engine`, `render`, `ui-egui`, including `question.rs:125,313,371`, `interaction.rs:77,220`, `slide.rs:2373`, `compose.rs:1934`, `properties/mod.rs:4816`, `selection.rs:466`, plus test files) and `Visual::Button` literals/matches (~10 places in `render/src/paint/mod.rs`, `render/src/tests.rs`, `render/src/u19_state_hover_tests.rs`).
- **Golden / byte-identical and render tests:** Existing byte-identical tests (`crates/course/src/tests.rs:2508, 6581, 6897, 7849, 7919`) and button render tests (`crates/render/src/tests.rs:1204, 10725`) will stay green once literals add `style: None` / `text_style: None`.

### 3. Concrete corrections for S1
- Match `Text`/`Shape`/`Timer` validation cleanly: error on `!style.color.is_valid()`, error on `!style.size.is_finite() || style.size <= 0.0 || style.size > 400.0` (matching `Timer` and `text_metrics::MAX_FONT_SIZE`), call `check_font_name(course, cx, &style.font, "kind/style/font")` (warning, like `Text`/`Shape`/`Timer`), and call `check_insets` on `kind/style/insets` (error on non-finite, warn outside `0..=100_000.0`, clamped in `text_box_layout` at `render/src/text_layout.rs:1928-1936`).
- Update `delta.rs:2801` to include `style.as_ref().map_or(0, |s| s.font.capacity().saturating_add(s.color.0.capacity()))`.
- Move format painter (`object.apply_style` in `crates/engine/src/commands/object.rs:1943,2014`) from S1 to S2 (keep S1 focused on model/render/audit/publish/delta/slide_size).

### 4. Step split and tests
- S1 does not need splitting once format painter moves to S2.
- Add tests for: `%var%` substitution on a styled button; flipped/rotated styled button; contrast audit with styled colour + large/bold size; `slide_size` scaling of styled vs unstyled button; XLIFF round-trip and `course.replace` preserving `Button.style`.

---

## S2 — Engine commands

### 1. Facts about today's code: Partly right
- Right: `text_parts()` (`crates/engine/src/commands/text.rs:290`) only covers `Text` and `Shape`; `text_parts_at` adds `Table`.
- Omitted:
  - `text.change_case` (`text.rs:596`) is listed in Today but completely absent from S2.
  - `object.set_autofit` (`text.rs:913`) also lives in `text.rs` and calls `text_parts_at`.
  - `m27_all_commands_undo_tests.rs:1766-1769` asserts **no duplicate command IDs** in `command_cases()`. Adding button cases to `command_cases()` would fail that test immediately.

### 2. Completeness and what would break
- **Do not put `ObjectKind::Button` into `text_parts()`:** `TextParts` requires `&mut Vec<TextRun>` and `&mut Vec<Paragraph>`, which `Button` lacks. Putting `Button` in `text_parts()` would also cause `object.set_autofit` to fall through to `"a table cell has no autofit setting"` (`text.rs:926`) and risk letting `text.set_paragraphs`/`text.set_link` run on buttons. Use a dedicated `ObjectKind::Button` branch in each command instead.
- **Accidental style materialisation bug:** S2 says "first `text.*` change on an unstyled button creates a `TextStyle`". That must apply **only** to formatting commands (`text.style_range` and `text.set_paragraph`), **never** to `text.set`, `text.change_case`, or `text.clear_formatting`. Editing a button's label text or case must leave `style: None` so automatic contrast stays alive.
- **Size validation mismatch:** `text.style_range` (`text.rs:480`) currently checks `sz <= 0.0` but not `sz > 400.0`. If S1 rejects `size > 400.0`, check `sz > 400.0` in `text.style_range` on buttons (or for all targets) so it returns a clean `BadParams` error.
- **CLI and MCP:** `apps/coursecraft-mcp` dispatches directly through `REGISTRY`, so widened `text.*` commands work automatically in both CLI and MCP. Keep `REGISTRY` `params` strings unchanged (or update the `docs/cli.md` table in lockstep, since a test checks `docs/cli.md` against `coursecraft-cli commands`). Update prose at `docs/cli.md:477`.

### 3. Concrete corrections for S2
- **`text.set` on Button:** Update `label` only; do not materialise `style`; refuse non-empty `runs` or `paragraphs` params with a clear error.
- **`text.change_case` on Button:** Apply `change_case_in_range(&[], label, range, change)` to `label` (sub-ranges work fine because no runs are needed) without materialising `style`.
- **`text.style_range` on Button:**
  - Accept whole-label ranges: `(start, end) == (0, 0)` OR `(start, end) == (0, label.chars().count())` (so empty label `""` with `(0, 0)` works). Refuse any partial range with a clear error.
  - Refuse `p.get("highlight").is_some()` and `shadow.is_some()` with a clear error (not representable on `TextStyle`).
  - Handle `baseline` per the Design 3 decision (apply to `style.baseline`, or refuse explicitly).
  - Materialise `style` using `button_default_style(fill, slide_bg_rgba)` computed from `slide.background` / `s.course.theme.background` before mutating `obj`.
  - Apply `weight` + `bold` with the same rule as runs (`text.rs:454-465`: `weight: Some(None)` clears `style.weight`; `weight: Some(Some(w))` sets `style.weight = Some(w)` and `style.bold = bold.unwrap_or(w >= 600)`), and clamp `letter_spacing` with `clamp_letter_spacing`.
- **`text.set_paragraph` on Button:** Materialise `style` with `button_default_style(fill, slide_bg_rgba)` if `None`, then apply `align`, `valign`, `wrap`, `direction`, and `insets` (reject non-finite insets; clamp or reject negative insets consistently with S1).
- **`text.clear_formatting` on Button:** Accept `(0, 0)` and `(0, label.chars().count())`; refuse partial ranges; set `*style = None` (even if `label` is empty). If `style` was already `None`, leave it `None` (and optionally set `s.skip_undo = true` or keep consistent with `Text`).
- **Explicit refusals on Button:** `text.set_paragraphs`, `text.set_link`, `object.set_autofit` (plus existing `text_style.apply` at `styles.rs:469`).
- **Format painter (`object.apply_style`, `crates/engine/src/commands/object.rs:1943,2014`):**
  - Copy `style.clone()` into `look.text_style` in `look_of` for Button.
  - Decide what copying from an **unstyled** button (`style: None`) onto a **styled** button does: either clear target button's `style` back to `None` (requires a flag on `Look`, e.g., `clear_button_style: bool`) or leave target's text style alone. Clearing it is cleaner for Button→Button format painting.
  - In `apply_look` for Button, apply `look.text_style` to `*style = Some(src.clone())` and ignore `look.run_extras` (`highlight`/`shadow`).

### 4. Step split and tests
- S2 does not need splitting.
- Do **not** add duplicate entries to `m27_all_commands_undo_tests::command_cases()`. Write a dedicated button undo/redo test using `assert_one_step_undo_redo`.
- Add tests for: materialisation on transparent/no-fill button on white slide (must get `#1F1F1F`, not `#FFFFFF`) and custom `theme.font` (must get `"Inter"`); `text.set` and `text.change_case` keeping `style: None`; `text.style_range` accepting `(0, 0)` and `(0, len)` and empty label, refusing partial range / `highlight` / `shadow`; `text.clear_formatting` returning to `None` and refusing partial range; refusals on `text.set_paragraphs`, `text.set_link`, `object.set_autofit`, `text_style.apply`; format painter Button↔Button and Text↔Button + undo; Submit buttons from `question.*` keeping `style: None`.

---

## S3 — Editor

### 1. Facts about today's code: Partly right
- **Conflates Format inspector and Text panel:** `crates/ui-egui/src/properties/shape_text.rs:663` is the **Text panel** (`show_text_panel`), not the Format inspector (`crates/ui-egui/src/properties/mod.rs:4816`). Today the Format inspector's Button arm shows only `Label`, `Fill`, `Fill style`, and `Effects` — it has no text formatting section at all.
- **Missed `text_format.rs:150,164`:** `if edit.is_button { return Err(BUTTON); }` explicitly blocks ribbon formatting during inline button edit.
- **Missed `properties/shape_text.rs:483`:** Skips committing dirty inline-edit text before Text panel commands when `e.is_button` is true (`!e.is_button`).
- **`Button Tools › Format` (`docs/ui/contextual-tabs.md:67-82`):** Confirmed — it has no text group today, so no new tab or group is needed. Update `docs/ui/ribbon.md:109` (which currently states button labels stay out of the ribbon).
- **`docs/ui/feature-parity.md:124`:** The `"Button styles, fill, border, effects"` row is `🟡` because borders and Quick Styles gallery are still missing. Updating its description keeps it `🟡`, so the summary counts (`feature-parity.md:14-28`) will not change unless a new `✅` row is added.

### 2. Completeness and what would break
- **Existing tests that will break:**
  - `crates/ui-egui/src/text_format_ribbon_tests.rs:116-121` (`the_ribbon_shows_the_state_and_says_why_when_it_cannot_act`) selects `"btn-start"` and asserts `ribbon::availability(..., TextOp::Bold, None).is_err()`. Update it to test an Image/Audio object for `NO_TEXT` and assert `Bold` is `Ok(())` on `"btn-start"` while `Bullets`/`Highlight`/`Shadow` are `Err(...)`.
  - `crates/ui-egui/src/tests.rs:22165` (`inline_button_label_edit_uses_the_painted_label_colour`) calls `inline_button_label_color_for_test` (`inline_edit.rs:680`). Keep it working if `inline_edit_text_props` gains a `slide_bg` parameter.
  - `crates/ui-egui/src/panels_tests.rs:279` and `text_format_ribbon_tests.rs:114` assert the exact empty-selection string (`"Select a text box, or a shape that holds text..."`). If you update that copy to mention buttons, update both tests too.
- **Ribbon availability (`crates/ui-egui/src/ribbon/mod.rs:161`) will not disable per-control actions on buttons:** Currently every `Action::Text(_)` shares one `Result<TextState, &'static str>` (`editor.ui.ribbon.text`). You must add per-`TextOp` availability checks.
- **Mixed selection (text box + button) will break `editor.run_batch`:** In `text_format::apply` (`text_format.rs:731`), clicking `Bullets`, `Numbering`, `Indent`, `LineSpacing`, `Shadow`, or `Highlight` on a mixed selection of a text box and a button will append a command for the button that S2 refuses, causing `editor.run_batch(&steps)` to abort the entire batch!
- **`show_text_controls` (`shape_text.rs:1632`) traps on buttons:**
  - It reads `props.inline_selection` and `TextEdit` cursor ranges (`lines 1659-1682`) and sends partial `start..end` ranges or writes `pending_caret_style` — both break on buttons.
  - It binds `"Text content"` (`line 2158`) to `props.text_body`, which `properties/mod.rs:920` never syncs for buttons (and which would duplicate the Format inspector's `"Label"` row at `properties/mod.rs:4829`).
  - It draws `show_shadow_highlight_row` (`line 2094`, when `!include_box_controls`, i.e., in the Text panel) without disabling it for buttons.
  - `show_text_panel` (`shape_text.rs:705`) calls `show_paragraph_controls` (Lists, Indent, Line Spacing, Space before/after, Link — all invalid on buttons) without disabling it for buttons.
  - `show_text_panel` (`shape_text.rs:646`) routes edits through `route_text_set_to_state` when `state_ctx.is_some()`, which would write `state.text_style` on a button even though Design 4 ignores it.

### 3. Concrete corrections for S3
- **`text_format.rs`:**
  - In `targets()`: replace `if edit.is_button { return Err(BUTTON); }` with returning `Ok(vec![Target { slide, object, cell: None, scope: Scope::Whole }])`.
  - In `stored_text()`: add `ObjectKind::Button { label, fill, style, .. }` returning `Cow::Borrowed(st)` or `Cow::Owned(button_default_style(fill, slide_bg))`, empty `runs`, empty `paragraphs`, `text: label`.
  - Track whether targets are all-buttons or mixed (e.g., `pub fn has_only_buttons(editor)` or store `all_buttons: bool` alongside `editor.ui.ribbon.text`).
  - In `ribbon/mod.rs::availability()`: when `all_buttons`, return `Err(tl!("Not available on buttons"))` for `TextOp::TextStyles`, `Shadow`, `Highlight`, `Bullets`, `Numbering`, `IndentLess`, `IndentMore`, `LineSpacing`.
  - In `text_format::apply()`: skip button targets for `Change::Shadow`, `Highlight`, `List`, `Indent`, `LineSpacing`, `LineHeight`, `NumberScheme`, `StartAt` so mixed selections apply cleanly to the text boxes without failing the batch.
- **Format inspector (`properties/mod.rs:4816`) AND Text panel (`properties/shape_text.rs:531`):**
  - Wire **both** panels (matching the CHANGELOG text "from the ribbon or the Format panel").
  - Pass a `button_mode` / `whole_label_only` flag to `show_text_controls`: force `TextStyleTarget::WholeObject`; disable Shadow and Highlight with a `tl!` reason; handle `baseline` (Superscript/Subscript) per Design 3; hide the duplicate `"Text content"` box in the Format inspector (and sync `props.text_body` from `label` in `properties/mod.rs:920` for the Text panel, or bind Text panel to `button_label`).
  - In `show_text_panel` for a button: disable the `Paragraph` section (`Lists`, `Indent`, `Line Spacing`, `Space before/after`, `Link`) with a `tl!` reason, and in `Text Box` draw `Autofit` disabled with a `tl!` reason while enabling `VAlign`, `Wrap`, `Direction`, and `Insets`.
  - When `state_ctx.is_some()` on a button, keep button text-style controls disabled with a `tl!` reason (`"Button text style is shared by all states"`).
- **In-place editing on the canvas (`crates/ui-egui/src/canvas/inline_edit.rs`):**
  - `inline_edit_text_props` (`line 1599`): use `style` when `Some` (`align`, `valign`, `insets`, font/size/weight/italic/colour/spacing) and `button_default_style(fill, slide_bg)` when `None`. Do not apply `sd.text_style` on buttons (`line 1659`).
  - `commit_inline_edit` (`line 537`): dispatch `"text.set"` instead of `"object.update"` without `"style"`, so committing an inline edit preserves `style` (and keeps `style: None` if unstyled).
  - Wrapping during inline edit (`lines 2154, 2204, 2288`): today `is_multiline = !edit.is_button` and `TextEdit::singleline` forces `wrap.max_width = f32::INFINITY` (`text_layout.rs:2237`), so wrapped multi-line button labels jump to one scrolling line during editing. Use `TextEdit::multiline` when `style.wrap` is true (consuming bare `Enter` before `TextEdit::show` so Enter still commits without inserting `\n`), and keep `singleline` when `wrap` is false.
  - Remove `!e.is_button` at `properties/shape_text.rs:483` so dirty inline button edits commit before Text panel commands.
  - `Ctrl+B`/`I`/`U` during inline button edit automatically route through `text_format::apply` (`inline_edit.rs:2476`) once `targets()` returns `Scope::Whole` — test that explicitly (and verify state inline edit still ignores shortcuts).

### 4. Step split and tests
- **Split S3 into two steps:**
  - **S3a — Ribbon, `text_format`, and canvas inline edit:** `text_format.rs`, per-`TextOp` ribbon availability, mixed-selection filtering, `inline_edit.rs` (styled layout, wrap/Enter handling, `"text.set"` commit, `hide_edited_text`, Ctrl+B/I/U), and updated `text_format_ribbon_tests.rs`.
  - **S3b — Text panel, Format inspector, and docs:** `properties/shape_text.rs` (`show_text_panel`, `show_text_controls` button mode, disabled Paragraph/Shadow/Highlight/Autofit, state-editing guard), `properties/mod.rs` (button Text section + `object.update` style preservation if not already done in S1), `docs/ui/ribbon.md`, `docs/ui/contextual-tabs.md`, `docs/ui/feature-parity.md`, `CHANGELOG.md`, and panel/inspector harness tests.
- **Additional S3 tests to add:**
  - Label and fill edits (including No Fill toggle) on a styled button preserve `style`.
  - Inline editing a styled button matches styled font/size/insets, commits with Enter without wiping `style`, and supports Ctrl+B/I/U + dirty-text commit in one undo step.
  - Mixed selection (text box + button) applies `Bold` to both and applies `Bullets`/`Highlight` only to the text box without failing the batch.
  - Editing a button's Hover/Down state keeps button text-style controls disabled in both ribbon and panels.
