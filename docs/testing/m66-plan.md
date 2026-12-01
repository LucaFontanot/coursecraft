# M66 plan: format the text on a button (font, size, colour, alignment, insets)

Source: request from PhilOB (tester), 2026-12-01: "greater control over the text within a button, such
as changing font, adjusting insets etc; currently a message is appearing for the text." With a button
selected, the Format inspector's text section and the ribbon's Font / Paragraph groups say "Select a
text box, or a shape that holds text". The owner approved planning it on 2026-12-01.

Base: `main` after PRs 19–21 are merged into it (they are tested together on local branch
`prs-19-21`; PR 21 changes the timeline and canvas in `crates/ui-egui`, so building on top of it avoids
conflicts). If the owner keeps those PRs out, base on `main` (0.8.1). (Milestone numbers M56–M65 are reserved for Luca's .story work.)

> **Reviewer notes (override the plan):**
> - **Confirm every item in the current code first.** File and line references below were checked on
>   2026-12-01 and may have moved.
> - Smallest safe change. Keep every CourseCraft rule: never crash (no unwrap/expect/panic in
>   non-test code; input-derived numbers are hostile), everything is a command, one runtime (player
>   and editor share `coursecraft-render`), layering (`cargo xtask layers`), wasm stays working
>   (build the web player at the end), clean-room wording, every user-facing string through `tl!`.
> - **Old courses must look and save exactly as today**: a button nobody has styled has no new field
>   in `course.json` (byte-identical round trip) and draws pixel-identical (add a render test).
> - Course-model change → update `docs/spec/course-model.md` (Button row/field table and JSON example)
>   in the same step. Editor UI changes → follow `docs/ui/` and update `docs/ui/contextual-tabs.md` (or
>   `ribbon.md`) and `docs/ui/feature-parity.md` with its summary counts in the same step. New or
>   widened commands → `docs/cli.md`. `CHANGELOG.md` line under "Unreleased", in plain words, and
>   commit it by hand (the driver's `git add` leaves CHANGELOG.md out).
> - Every step adds tests that would fail without it. Dependencies: only what is already in `Cargo.lock`.

> **Plan check by Gemini 4 Neon (2026-12-01), accepted by Claude. These override the parts below.**
> The full check is in `docs/testing/m66-plan-check.md`; follow it wherever it is more specific than
> this plan (its file and line references, its test lists, its "concrete corrections" per step).
> - **One shared helper** `button_default_style(fill, slide_bg) -> TextStyle` in `coursecraft-course`:
>   font `"Inter"` (what unstyled buttons draw today, NOT `TextStyle::default()`'s font, so custom-theme
>   courses don't jump), size 20, centred, middle, wrap true, no insets, horizontal, colour from
>   `button_label_color(fill, slide_bg)` with the slide background computed exactly as `paint_items`
>   does (slide background, else theme background, over white) — never `None`, or no-fill buttons turn
>   white-on-white. Used by engine materialisation, `text_format::state`/`stored_text`, both panels and
>   `inline_edit`.
> - **Materialise only on formatting commands** (`text.style_range`, `text.set_paragraph`, format
>   painter). `text.set`, `text.change_case` (supported on buttons, sub-ranges fine) and
>   `text.clear_formatting` (whole label → `style = None`) never create a style.
> - **Not on buttons** (refused by the engine, drawn disabled with a `tl!` reason in the UI, and
>   skipped for button targets in a mixed selection so the batch never aborts): lists, numbering,
>   indent, line spacing / line height / space before / after (they live on `Paragraph`), links,
>   autofit (`object.set_autofit`), text styles, text shadow, highlight, superscript/subscript
>   (`baseline`), partial character ranges, and per-state text styles (a button state's `text_style`
>   is ignored on buttons and its controls are disabled: "Button text style is shared by all states").
> - **Engine:** no Button arm in `text_parts()` (it needs runs/paragraphs); a dedicated Button branch
>   per command. `text.style_range` accepts `(0,0)` or `(0, label length)`, checks size `> 400` as an
>   error, follows the bold/weight rule and `clamp_letter_spacing`. No duplicate ids in
>   `m27_all_commands_undo_tests::command_cases()`: write a dedicated button undo/redo test.
> - **Validation** as `Text`/`Shape`/`Timer`: colour invalid = error; size non-finite, ≤ 0 or > 400 =
>   error; `check_font_name` (warning); `check_insets`. Check `fill.is_valid()` inside the Button arm.
>   Leave `Course::font_families` alone; add a Button arm to `collect_object_faces` in publish.
> - **Also in S1:** `slide_size.rs` scales a button's style; `audit.rs::check_button` uses the style's
>   size/weight (large-text threshold) and composites a translucent colour; `Visual::Button` keeps `label`
>   as its only text and gains a resolved style (so `%var%` substitution, `hide_edited_text` and
>   `access.rs` keep working); styled text is not clipped (same as shape text) and is un-mirrored on
>   flips like shape text; every UI `object.update` that rebuilds a button kind
>   (`properties/mod.rs` label/fill edits, `inline_edit.rs` commit) keeps `style`.
> - **Format painter** moves to S2: copies a button's style; painting an unstyled button onto a styled
>   one clears the target's style; highlight/shadow extras ignored on buttons.
> - **S3 is split** into S3a (ribbon `text_format` + per-`TextOp` availability + mixed selection +
>   canvas inline edit: styled layout, multiline when wrap is on with Enter still committing, commit
>   through `text.set`, Ctrl+B/I/U) and S3b (Text panel and Format inspector button mode, both wired;
>   docs `ribbon.md` line about button labels, `contextual-tabs.md`, `feature-parity.md` row text,
>   CHANGELOG). Update the existing tests Neon lists (`text_format_ribbon_tests.rs`,
>   `inline_button_label_edit_uses_the_painted_label_colour`, the empty-selection message tests).

## Today (confirmed 2026-12-01)

- Model: `ObjectKind::Button { label: String, fill, fill_style }` (`crates/course/src/model/objects.rs`).
  The label is plain text; there is no style.
- Drawing: `crates/render/src/paint/mod.rs`, `Visual::Button`: the label is always 20 px (× scale) in the
  default slide font (`crate::font::slide_font(ctx, false, false, size)`), centred both ways, no insets,
  and its colour is picked automatically for contrast by `coursecraft_course::button_label_color(fill,
  backdrop)` (`crates/course/src/audit.rs`). `compose.rs` builds `Visual::Button` from the object and its
  state overrides (a state may override the label text and fill).
- Engine: the `text.*` commands (`text.set`, `text.style_range`, `text.clear_formatting`,
  `text.change_case`, `text.set_paragraph`, `text.set_paragraphs`, `text.set_link`;
  `crates/engine/src/commands/text.rs`) reach text through `text_parts()`, which knows only `Text` and
  `Shape` (and table cells via `text_parts_at`). Insets go through `text.set_paragraph`.
- Editor: `crates/ui-egui/src/text_format.rs` (`targets`, `state`, `apply`) decides what the ribbon's
  Font/Paragraph groups act on; `NO_TEXT` and `ribbon/mod.rs:126` give the message; the Format
  inspector's text section is `crates/ui-egui/src/properties/shape_text.rs` (message at ~line 663). The
  button label is edited in place on the canvas (`canvas/inline_edit.rs`, which already special-cases
  buttons).
- Other readers of a button's look: the accessibility audit's contrast check (`button_label_color`),
  `crates/render/src/access.rs` (label text and focus rects), publish font embedding
  (`collect_used_font_faces` / `collect_used_font_weights` in `crates/publish/src/lib.rs`, and
  `Course::font_families` in `crates/course/src/lib.rs`), the MP4/PDF exports (through render), the
  format painter, and `delta.rs` capacity accounting.

## Design (decided)

1. **Model:** add `style: Option<TextStyle>` to `ObjectKind::Button`, `#[serde(default,
   skip_serializing_if = "Option::is_none")]`. `None` = today's look exactly. Whole-label styling only:
   no per-character runs and no paragraph list on buttons in this milestone (bold on one word is a
   later, separate job).
2. **First edit materialises today's look:** the first `text.*` change on an unstyled button creates a
   `TextStyle` equal to what is drawn now (default font, 20 px, centred, middle, no insets, wrap as
   today) and then applies the change. Colour: the materialised style takes the automatic contrast
   colour the button shows at that moment (`button_label_color(fill, None)`), and from then on it is a
   plain colour the author controls (it no longer follows later fill changes). `text.clear_formatting`
   sets `style` back to `None`, which brings the automatic colour back. No extra "auto" field. Write
   this rule in `course-model.md`.
3. **What applies to a button:** font, size, bold/weight, italic, underline, strikethrough, colour,
   letter spacing, horizontal align, vertical align, wrap, insets, text direction. Not on buttons
   (controls stay disabled with a short reason, through `tl!`): lists, numbering, indent levels, line
   spacing if the label layout cannot honour it cleanly, tab stops, columns, links, autofit, text
   styles (`text_style.apply`), and character ranges.
4. **States:** the style is shared by all of the button's states (Normal, Hover, Down, Disabled, …); a
   state's label-text override still works. Per-state text styles are out of scope.
5. **Player:** one renderer, so the published course draws the styled label automatically; the web
   player needs no separate code. Keyboard focus rects and screen-reader text keep working.

## Steps

**S1 — Model and drawing.**
- Add the field. Validation: font name non-empty and ≤ the existing
  limit, size within the same bounds `Text` uses, insets finite and ≥ 0, clamp like shapes do.
- `compose.rs` / `paint/mod.rs`: when `style` is `Some`, lay the label out with the shape-text label
  path (font, size, weight, italic, decorations, letter spacing, align, valign, wrap, insets,
  direction), clipped to the button; when `None`, keep today's code path untouched.
- Accessibility audit: contrast check uses the style's colour when `style` is set, `button_label_color`
  when it is `None`. `access.rs`: focus rect and text unchanged in meaning.
- Publish: `collect_used_font_faces`, `collect_used_font_weights` and `Course::font_families` include a
  styled button's font (fonts auto-embed at publish; a missing font is reported like any other).
- `delta.rs` capacity, format painter (copy text look from/to a button where it makes sense), and every
  exhaustive `match` on `ObjectKind::Button`.
- Docs: `course-model.md`. Tests: round trip with and without `style` (unstyled = byte-identical);
  validation rejects bad sizes/insets; render test unstyled = identical pixels to today, styled = font,
  size and insets visibly applied; publish embeds a button-only font; contrast audit uses the explicit
  colour.

**S2 — Engine commands.**
- `text_parts()` (or a sibling) gains a Button branch for whole-label changes. `text.style_range` on a
  button applies to the whole label (a `start/end` that is not the whole label is refused with a clear
  error), `text.set_paragraph` applies align/valign/insets/wrap/direction, `text.set` sets the label,
  `text.clear_formatting` sets `style` back to `None` (today's look). Commands that cannot apply
  (lists, links, change of paragraphs list) refuse with a clear error rather than silently doing
  nothing. Undo/redo as for shapes.
- Add the cases to `m27_all_commands_undo_tests.rs` `command_cases()` where the harness covers object
  kinds, the registry metadata test if parameters changed, and `docs/cli.md` (say that `text.*` work on
  buttons, whole label only).
- Tests: each supported command on a button, its undo, the refusals, and that a Submit button made by
  `question.*` still has `style: None`.

**S3 — Editor (split into S3a and S3b, see the plan check box).**
- `text_format::targets` accepts a selected button as a `Scope::Whole` target (also several buttons, or
  buttons mixed with text boxes); while editing a button label in place on the canvas, character-level
  changes act on the whole label. `state()` reports the button's resolved look (today's defaults when
  unstyled) so the font box, size box and toggles show real values.
- Ribbon Font / Paragraph groups and the Format inspector's text section work for buttons; controls
  from Design 3's "not on buttons" list are drawn disabled with their reason. Remove the "Select a text
  box…" message for buttons. Button Tools contextual tab: if it lists a text group in `docs/ui/`, wire
  it; otherwise do not add new tabs.
- In-place editing on the canvas draws the label in the styled font/size so the caret matches.
- Docs: `contextual-tabs.md` / `ribbon.md` rows and `feature-parity.md` (the "Button styles, fill,
  border, effects" row and the summary counts). CHANGELOG line, for example: "Buttons: change the
  font, size, colour, alignment and inner margins of a button's text from the ribbon or the Format
  panel."
- Tests (egui harness, like `text_format_ribbon_tests.rs`): selecting a button enables the Font group
  and changing the font dispatches the command; insets edit from the inspector; disabled controls show
  their reason; mixed selection of a text box and a button.

## Gates

Quick crate checks per step; full `cargo xtask ci` after S3, in a fresh `CARGO_TARGET_DIR`; release perf
tests (`cargo test --release -p coursecraft-ui-egui perf_tests -- --ignored --test-threads=1`); web player
build (`cargo xtask build-player`) at the end; one hands-on check: style a button, publish, open the
package's `course.json` and confirm the style and embedded font.

## Report

Per step: done / partly / skipped with reason, and any control left disabled on buttons with its reason.
