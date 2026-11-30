# M55c plan: media file names with special characters in the web player, and the last four big-file splits

Base: branch `m55` (M55a refactor + M55b fixes, verified 2026-11-30). Two parts, done in this order: Part 1 (a small behaviour fix), then Part 2 (pure moves).

> **Reviewer notes (override the plan):**
> - Confirm every item in the current code first (M55a and M55b moved code). Smallest safe change; never crash; one runtime; layering; wasm stays working (build the web player after Part 1 and at the end); clean-room.
> - Part 1 changes how the published web player builds URLs: update `docs/spec/triggers.md` (and `docs/spec/course-model.md` if it describes media paths) in the same step, add a `CHANGELOG.md` line under "Unreleased", and add regression tests.
> - Part 2 is **zero behaviour change**: cut and paste whole items into submodules, fix `use` lines and visibility (`pub(crate)`/`pub(super)`), re-export with `pub use` so no caller outside the crate changes. No renames, no logic edits, no test changes except moving them. One file per step. Every existing test passes unchanged.
> - Dependencies: only what is already in `Cargo.lock` (offline).

## Part 1: media names with `#`, `%`, spaces or accents fail to load in the web player

Problem: the published web player builds relative URLs with plain string formatting, so a file named `my video #2.mp4` is requested as `media/my video #2.mp4`: the browser cuts the URL at `#` (and treats `%` as an escape, `?` as a query), so the file is not found. Known places (check for more with a search for `"media/` and `format!("media`):
- `apps/coursecraft-player/src/media.rs` (web media fetch, `format!("media/{next_src}")`)
- `apps/coursecraft-player/src/web_object.rs` (folder web object `format!("media/{path}/{entry}")`)
- `crates/logic/src/run.rs` (open-resource effect for packaged files, `url: format!("media/{src}")`)
- any web video/audio element `src`, poster, caption track, font or image URL the player or web editor builds from a media path.

Fix:
- One shared helper that percent-encodes each `/`-separated path segment per RFC 3986 (keep `A–Z a–z 0–9 - . _ ~` and `/`, encode every other UTF-8 byte as upper-case `%XX`), the same rule as M55b's SCORM manifest `encode_manifest_href` in `crates/scorm`. Put it in the lowest crate that every caller can use under `cargo xtask layers` (a crate both `coursecraft-logic` and the player already depend on; do not add a new crate), and make `crates/scorm` use it too instead of its private copy, if layering allows. Byte-identical output for names using only the kept characters.
- Use it wherever a URL is built from a media path. Never encode full external `https://` URLs.
- The local preview server (`apps/coursecraft/src/preview_server.rs`) already percent-decodes request paths; confirm with a test that an encoded name with `#`, `%`, a space and `é` is served. Check the desktop player's file loading (`DesktopMediaSource`) is unaffected (it reads files, not URLs).
- Tests: the helper (kept characters unchanged; `#`, `%`, `?`, space, `é` encoded); the open-resource effect URL; the web object folder URL; the preview server serving an encoded name.

## Part 2: split the four largest remaining files (left out of M55a because M55b was changing them)

Pure moves, one file per step, as suggested in section 4.3 of `Output/carbon-review-2026-11-29.md`:
1. `crates/logic/src/run.rs` → `run/mod.rs` (core queue and step loop), `run/navigation.rs`, `run/questions.rs`, `run/layers_states.rs`, `run/intersections_drag.rs` (split the `impl Player` blocks across files).
2. `crates/course/src/model.rs` → `model/` with `types.rs`, `objects.rs`, `triggers.rs`, `questions.rs`, `theme.rs`, keeping every `coursecraft_course::*` path through `pub use`. Serde attributes and field order unchanged (course.json output must stay byte-identical; the existing golden and round-trip tests prove it).
3. `crates/course/src/validate.rs` → `validate/` with `slides.rs`, `objects.rs`, `triggers.rs`, `questions.rs`. Messages and their order unchanged.
4. `crates/ui-egui/src/properties.rs` (about 14,000 lines) → `properties/mod.rs` (`PropertiesState`, sync, dirty flush), `properties/slide.rs`, `properties/shape_text.rs`, `properties/media.rs`, `properties/inputs.rs`, `properties/table_chart.rs`. If it is too big for one step, split it into two steps.

## Report

Per item: done / partly / skipped with reason; for Part 2 the old and new file sizes.
