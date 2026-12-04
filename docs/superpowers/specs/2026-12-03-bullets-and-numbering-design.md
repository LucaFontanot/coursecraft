# Bullets and numbering, complete

Status: draft for the owner's approval (2026-12-03). Approach A chosen by the owner on 2026-12-03.

## Why

Storyline gives authors a full Bullets and Numbering window: a gallery of bullet styles, size as a
percentage of the text, colour, any symbol from a symbol font, and numbering formats. CourseCraft
already stores a custom glyph, colour and size per paragraph, but no editor control sets them, so
every list uses the three default dots. The owner wants the same depth, plus Material icons as
bullets (the icon library is already bundled), and the `.story` and PowerPoint importers need the
same model to bring bullets across faithfully.

## Goals

- **Bullets ▾ gallery** in Home ▸ Paragraph (the Bullets button becomes a split button, like
  Numbering ▾ already is): None plus a set of ready bullet styles drawn in our own look, Recently
  used, and **Bullets and Numbering…** at the bottom. Numbering ▾ also gets the dialog entry.
- **Bullets and Numbering window**, two tabs:
  - *Bulleted*: the style gallery, **Size** (% of text, 25–400), **Colour** (theme colour picker,
    "Automatic" = text colour), **Symbol…** and **Icon…** buttons, a live preview of three lines.
  - *Numbered*: format gallery (existing 7 schemes plus the formats below), **Start at**, Size %,
    Colour, preview.
  - *Both tabs*: **Indent** — text indent and bullet position (hanging) in the current text unit
    (points or pixels, from M69's `TextUnit`, same 0.1 rounding), for the selected paragraphs.
- **Symbol window** for bullets: font list Wingdings, Wingdings 2, Wingdings 3, Webdings, Symbol
  and "Unicode symbols", a glyph grid, Recently used, character code. Every symbol-font glyph is
  stored as its **Unicode equivalent** and drawn with a bundled open symbol font, so it looks the
  same in the editor, the desktop player and the web player. Glyphs with no Unicode equivalent are
  not offered.
- **Icon bullets**: Icon… opens the existing Material icon picker in a new "bullet" mode; the
  paragraph stores the icon's path data (self-contained, like the Icon object).
- **More number formats**: `1`, `1)`, `(1)`, `a)`, `(a)`, `A)`, `I.`, `i)` alongside the existing
  seven (the ones Storyline's Plain / Parentheses / Period cover and PowerPoint's common autonum types).
- **Bullets visible while editing text** on the canvas (today they disappear and the text jumps
  left while the in-place editor is open).
- **Importers**: PowerPoint `buFont` (symbol fonts through the same table), `buSzPct` as a
  percentage, `marL`/`indent`, the extra autonum types; `.story` `BulletChar` + `BulletFont`,
  `Size`, `Color`, `Start`, `ListTypeFormat`, `LeadingMargin`/`FirstLineMargin`, each after a
  sample confirms its meaning (`docs/formats/story/` rules).
- The same settings through commands (CLI, MCP) and named text styles.

## Non-goals

- Picture bullets from an image file (PowerPoint `buBlip`, Storyline `BulletPicture`): reported by
  the importers, not built now.
- Multi-level list presets ("1. / 1.1 / 1.1.1") and outline numbering across levels.
- Bundling Microsoft's symbol fonts, or reading installed symbol fonts (breaks the web player).

## Anti-goals

- A bullet that looks right in the editor but different or missing in a published course.
- Copying Storyline's window layout, icons or wording (clean-room: same capability, our look).

## Constraints

- Model changes are additive and optional (`#[serde(default, skip_serializing_if)]`); every saved
  course opens unchanged. `Paragraph` has `deny_unknown_fields`, so older CourseCraft versions
  refuse files using new fields — normal for new features (CHANGELOG says so).
- L0–L5 stay wasm-clean; the symbol font is bundled for desktop and web; its size counts against
  the web player (subset it to the mapped glyphs).
- Golden rules: never crash; hostile input (glyph strings, path data, sizes) is capped and validated.
- Spec first: `docs/spec/course-model.md` documents every paragraph field (today `bullet`,
  `bullet_color`, `bullet_size`, `number_scheme` and `start_at` are missing from it).
- UI follows `docs/ui/`: `ribbon.md`, `feature-parity.md` (+ counts) and a dialog entry updated in
  the same change; strings through `tl!`.

## Approaches

- **A — Unicode equivalents drawn with a bundled open symbol font (chosen by the owner).** The
  Symbol window shows the Wingdings/Symbol/Webdings layouts, but stores Unicode. Works everywhere,
  and the importers reuse the table. Cost: a few legacy glyphs have no Unicode twin and are left
  out; a bundled font subset (~100–200 KB) for the web player.
- B — Use the installed Windows font. Exact on Windows desktop only; missing on the web player,
  macOS and Linux. Rejected: breaks published courses.
- C — Convert symbols to vector icons. Uniform with icon bullets but needs vector data for every
  glyph; no gain over A since A's font draws them as vectors anyway.

## Design (proposed)

### Model (`coursecraft-course`, `Paragraph`)

| Field | Type | Meaning |
|---|---|---|
| `bullet` | existing `Option<String>` | the glyph, one grapheme, capped at 8 bytes; Unicode only |
| `bullet_icon` | new `Option<BulletIcon>` | `{ name, style, path, even_odd }`, same caps as `ObjectKind::Icon`; wins over `bullet` |
| `bullet_scale` | new `Option<f32>` | size as a fraction of the first run's size, `0.25..=4.0`; wins over `bullet_size` |
| `bullet_size` | existing | absolute px, kept for old files and PowerPoint `buSzPts` |
| `bullet_color` | existing | |
| `number_scheme` | existing enum + 8 new variants | |
| `margin_left` | new `Option<f32>` | text start from the box's left inset, px, `0..=2000`; `None` = `(level+1)×24` as today |
| `indent` | new `Option<f32>` | marker position relative to `margin_left`, px, `-2000..=2000` (negative = hanging); `None` = today's marker placement |

Validation in `validate/objects.rs`; `named_styles.rs` carries the new fields.

### Runtime and rendering (`coursecraft-render` `text_layout`)

- The marker size is `bullet_scale × run size`, else `bullet_size`, else run size.
- Icon bullets: `paint_marker` fills the icon path (`vector_icon`) into a square of the marker
  size, centred on the x-height (M69 rule), in the marker colour.
- Glyph bullets fall back from the run's font to the bundled symbol font (`font.rs` fallback chain),
  so `⬥ ➢ ✓ ☐ ◆` draw from the font, not the hand-drawn vector shapes (kept only for glyphs no
  bundled font has).
- `margin_left` / `indent` replace `INDENT_STEP` when set (also in the engine's point-text metrics,
  `LIST_INDENT_STEP`).
- The in-place editor's layout job draws the same markers and indents.

### Symbol table (`coursecraft-course` or a small standalone crate)

`symbol_font_to_unicode(font: SymbolFont, byte: u8) -> Option<char>` for Wingdings 1–3, Webdings and
Symbol, built from the public Unicode mapping data (Unicode 7.0 added the Wingdings/Webdings
repertoire; the source is cited in the file). Shared by the Symbol window and both importers.
Bundled font: a subset of Noto Sans Symbols 2 (SIL OFL) covering exactly the mapped characters,
with `ATTRIBUTION.md` and the font README updated.

### Commands (`coursecraft-engine`)

`text.set_paragraphs` accepts `bullet`, `bullet_icon`, `bullet_scale`, `bullet_color`,
`margin_left`, `indent` (and `null` to clear each), with the same range checks as validation.
Table cells and named styles already take whole `Paragraph`s.

### Editor (`coursecraft-ui-egui`)

- Ribbon: Bullets becomes `ToggleSplit` with the Bullets ▾ gallery; both galleries end with
  "Bullets and Numbering…". Gallery tiles draw from the renderer (true preview).
- Bullets and Numbering window (new file `bullets_dialog.rs`), Symbol window (extends
  `insert_text.rs`'s symbol window with a "for a bullet" mode and the symbol-font sets), icon picker
  bullet mode (`icon_ui.rs` `PickerMode::Bullet`).
- Text panel ▸ Paragraph: a "Bullet…" button opening the window; indent fields.
- OK applies one `text.set_paragraphs` (one undo step) to the selected paragraphs, or the whole box
  when the box is selected.

### Importers

- PowerPoint (`crates/pptx/src/text.rs`): `buFont` + `buChar` through the table; `buSzPct` →
  `bullet_scale`; `marL`/`indent` → `margin_left`/`indent`; more `buAutoNum` types.
- `.story` (`crates/story/src/import/text.rs`): the `ListStyle` attributes and paragraph margins,
  each only after a sample confirms it, catalog rows moved to `mapped`.

### Rules settled after the builder check (controller's calls)

- **Same look everywhere is hard.** The symbol table only offers characters the bundled font
  draws; a test fails the build if any mapped character is missing from the bundled font. An
  importer meeting a symbol-font code with no mapping writes the default bullet `•` and adds an
  import report row ("bullet symbol replaced").
- **Indents are per paragraph** (like PowerPoint's `marL`/`indent` on each paragraph). The window
  applies them to the selected paragraphs; no per-level table.
- **Size:** the Size % control writes `bullet_scale` and clears `bullet_size`. A paragraph with only
  `bullet_size` shows it as a percentage of its first run's size. "Automatic" (100 %) is both `None`.
- **Glyph, icon and none exclude each other.** Setting `bullet_icon` clears `bullet` and vice
  versa; `text.set_paragraphs` refuses both in one call. The "None" tile writes `list: none`; a
  bullet tile writes `list: bullet` plus its glyph (or clears it for the default dots).
- **Mapping source:** the Unicode Consortium's published Wingdings/Webdings repertoire data (Unicode
  7.0) and its Symbol font mapping, cited in the file; if a source's terms are unclear, the table is
  built from Unicode character names (facts), never from a third-party table. The Symbol window
  shows the Unicode characters drawn with the bundled font, arranged in the symbol font's order.

## Left to the builder

Gallery contents (which ready-made bullets), exact window layout in our design system, the
number-format names, how Recently used is stored (editor prefs), tile drawing details.

## Open for the owner

- A `.story` sample with varied bullets (symbol font, size %, colour, numbering formats, indents).
  Without one, the `.story` mapping waits and only the PowerPoint importer is scheduled.
