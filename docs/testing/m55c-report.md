# M55c Report — Web Player Media URL Encoding & Final Four Big-File Splits

**Milestone:** M55c (Web player media URL percent-encoding + final four big-file splits from section 4.3 of the 2026-11-29 Carbon review — pending release)  
**Plan:** [`docs/testing/m55c-plan.md`](m55c-plan.md)  
**Scope:** Two parts across 6 steps (`S1`–`S6`): Part 1 (`S1`) adds shared RFC 3986 path-segment percent-encoding for relative media URLs in the web player and runtime, with spec/changelog updates and regression tests; Part 2 (`S2`–`S6`) performs zero-behaviour-change pure-move splits of the four remaining large files (`crates/logic/src/run.rs`, `crates/course/src/model.rs`, `crates/course/src/validate.rs`, and `crates/ui-egui/src/properties.rs`).

## Plan Item Status & Part 2 File Sizes

| Plan Item | Step(s) | Status | Old Size → New Size / Structural Result | Notes |
|---|---|---|---|---|
| **Part 1** — Percent-encode media URLs in web player & runtime | S1 | **Done** | Added `percent_encode_url_path` and `media_url` in `crates/course/src/media.rs` (`406` lines total), re-exported from `coursecraft-course`, and wired every relative `media/` URL builder in `coursecraft-logic` and `apps/coursecraft-player`. | `crates/scorm/src/lib.rs::encode_manifest_href` stays standalone (with a cross-reference comment) because `coursecraft-scorm` is L0 and cannot depend on L1 `coursecraft-course` under `cargo xtask layers`; both implement identical RFC 3986 byte-for-byte encoding. |
| **Part 2.1** — `crates/logic/src/run.rs` | S2 | **Done** | **`5,913` lines → `5,969` lines across 5 files** under `crates/logic/src/run/`: `mod.rs` (`3,706`), `navigation.rs` (`512`), `layers_states.rs` (`274`), `intersections_drag.rs` (`419`), `questions.rs` (`1,058`). | Pure move of all 143 functions; preserves S1's `coursecraft_course::media_url(src)` in `open_resource`; zero files outside `crates/logic/src/run/` touched; zero test edits. |
| **Part 2.2** — `crates/course/src/model.rs` | S3 | **Done** | **`5,525` lines → `5,625` lines across 6 files** under `crates/course/src/model/`: `mod.rs` (`57`), `types.rs` (`1,286`), `objects.rs` (`3,295`), `theme.rs` (`414`), `triggers.rs` (`324`), `questions.rs` (`249`). | Pure move of all 365 top-level items; serde attributes, field order, defaults, and `pub use` re-exports preserved verbatim; zero external files or tests touched. |
| **Part 2.3** — `crates/course/src/validate.rs` | S4 | **Done** | **`5,492` lines → `5,544` lines across 5 files** under `crates/course/src/validate/`: `mod.rs` (`1,590`), `slides.rs` (`762`), `objects.rs` (`2,166`), `triggers.rs` (`579`), `questions.rs` (`447`). | Pure move of all 118 top-level items; validation messages, paths, severities, and emission order verbatim-identical; zero external files or tests touched. |
| **Part 2.4** — `crates/ui-egui/src/properties.rs` | S5, S6 | **Done** | **`14,018` lines → `14,093` lines across 6 files** under `crates/ui-egui/src/properties/`: `mod.rs` (`6,470`), `slide.rs` (`1,493`), `shape_text.rs` (`4,043`), `media.rs` (`621`), `inputs.rs` (`1,111`), `table_chart.rs` (`355`). | Split cleanly into two steps per plan (`S5`: `14,018` → `mod.rs` `11,095` + `slide.rs` `1,493` + `inputs.rs` `1,111` + `table_chart.rs` `355`; `S6`: `mod.rs` `11,095` → `6,470` + `media.rs` `621` + `shape_text.rs` `4,043`). Zero external files or tests touched. |

## What Shipped Per Step (`S1`–`S6`)

| Step | Plan Item(s) | Summary | Review Verdict |
|---|---|---|---|
| **S1** | Part 1 | **Percent-encode media URLs in web player and runtime.** Added `percent_encode_url_path` and `media_url` (keeping RFC 3986 unreserved bytes `A–Z a–z 0–9 - . _ ~` and `/` intact, encoding all other UTF-8 bytes as uppercase `%XX`, wasm-safe with `std::fmt::Write`) in `crates/course/src/media.rs` and re-exported them in `crates/course/src/lib.rs`. Documented the L0 mirror relationship above `encode_manifest_href` in `crates/scorm/src/lib.rs`. Updated `Player::open_resource` (`crates/logic/src/run.rs`) to emit `coursecraft_course::media_url(src)` for `ResourceTarget::File` (leaving `ResourceTarget::Url` unchanged), added `web_media_url` in `apps/coursecraft-player/src/media.rs` for `WebMediaSource::maybe_start_next` (leaving `DesktopMediaSource` reading literal unencoded paths), and added `web_object_url` in `apps/coursecraft-player/src/main.rs` + `web_object.rs` for `WebSource::Folder` (leaving `WebSource::Url` unchanged). Updated `docs/spec/triggers.md`, `docs/spec/course-model.md`, and `CHANGELOG.md` (`## Unreleased`), and added 6 `m55c_p1_*` regression tests. | `OK` |
| **S2** | Part 2.1 | **Split `crates/logic/src/run.rs` into `crates/logic/src/run/` submodules.** Replaced `crates/logic/src/run.rs` (`5,913` lines) with `run/{mod,navigation,layers_states,intersections_drag,questions}.rs` (`3,706` / `512` / `274` / `419` / `1,058` lines), splitting `impl Player` blocks by area, preserving S1's `media_url` call and explicit `pub(crate) use` re-exports (`seed_for`, `shuffled_ids`, and `#[cfg(test)] sequence_order`), with zero wildcard imports and zero test edits. | `OK` |
| **S3** | Part 2.2 | **Split `crates/course/src/model.rs` into `crates/course/src/model/` submodules.** Replaced `crates/course/src/model.rs` (`5,525` lines) with `model/{mod,types,objects,theme,triggers,questions}.rs` (`57` / `1,286` / `3,295` / `414` / `324` / `249` lines), keeping every struct, enum, field order, serde attribute, default, const, and impl body verbatim-identical and explicitly re-exporting all public items in `model/mod.rs` (zero wildcard imports, zero `cargo doc` warnings, zero test edits). | `OK` |
| **S4** | Part 2.3 | **Split `crates/course/src/validate.rs` into `crates/course/src/validate/` submodules.** Replaced `crates/course/src/validate.rs` (`5,492` lines) with `validate/{mod,slides,objects,triggers,questions}.rs` (`1,590` / `762` / `2,166` / `579` / `447` lines), keeping every validation message, path, severity, emission order, and public/crate export (`MAX_CONDITION_DEPTH`, `Severity`, `Issue`, `valid_name`, `impl Course`) verbatim-identical (zero wildcard imports, zero `cargo doc` warnings, zero test edits). | `OK` |
| **S5** | Part 2.4 (part 1) | **Split `crates/ui-egui/src/properties.rs` into `properties/{mod,slide,inputs,table_chart}.rs`.** Replaced `properties.rs` (`14,018` lines) with `mod.rs` (`11,095`), `slide.rs` (`1,493`, 19 functions), `inputs.rs` (`1,111`, 15 functions), and `table_chart.rs` (`355`, 1 function), with explicit `pub use` / `pub(crate) use` re-exports (zero wildcard imports) and zero external file or test edits. | `OK` |
| **S6** | Part 2.4 (part 2) | **Extract `media.rs` and `shape_text.rs` from `crates/ui-egui/src/properties/mod.rs`.** Reduced `properties/mod.rs` from `11,095` to `6,470` lines by moving 13 items verbatim into `media.rs` (`621` lines) and 57 items verbatim into `shape_text.rs` (`4,043` lines), preserving all `pub` / `pub(crate)` exports (zero wildcard imports) with zero external file or test edits. | `OK` |

## Test Coverage (`M55c-01`–`M55c-06`, 6 New Tests)

| ID | Step | Plan Item | Crate / File | Coverage |
|---|---|---|---|---|
| `M55c-01` | S1 | Part 1 | `coursecraft-course` (`src/tests.rs`) | `m55c_p1_percent_encode_url_path_keeps_unreserved_and_slashes`: verifies RFC 3986 unreserved ASCII (`A–Z`, `a–z`, `0–9`, `-`, `.`, `_`, `~`) and `/` stay byte-identical in `percent_encode_url_path` and `media_url` |
| `M55c-02` | S1 | Part 1 | `coursecraft-course` (`src/tests.rs`) | `m55c_p1_percent_encode_url_path_encodes_special_and_utf8`: verifies `#`, `%`, `?`, spaces, parentheses, and UTF-8 (`café`) are encoded as uppercase `%XX` while preserving `/` separators |
| `M55c-03` | S1 | Part 1 | `coursecraft-logic` (`src/tests.rs`) | `m55c_p1_open_resource_encodes_file_url_and_keeps_external_url`: verifies `Input::OpenResource` percent-encodes `ResourceTarget::File` URLs (`docs/my guide #2 100%?café.pdf`), keeps plain file paths unchanged, and leaves `ResourceTarget::Url` (`https://example.com/path?a=1&b=2#top`) unencoded |
| `M55c-04` | S1 | Part 1 | `coursecraft-player` (`src/tests.rs`) | `m55c_p1_web_media_url_and_web_object_url_encode_paths_not_external_urls`: verifies `web_media_url` and `web_object_url` (`WebSource::Folder` path + entry) percent-encode special/UTF-8 characters while leaving plain paths and `WebSource::Url` untouched |
| `M55c-05` | S1 | Part 1 | `coursecraft-player` (`src/media.rs`) | `m55c_p1_desktop_media_source_loads_unencoded_special_char_filename`: verifies `DesktopMediaSource::get` reads literal unencoded filenames (`my clip #2 100% café.bin`) from disk |
| `M55c-06` | S1 | Part 1 | `coursecraft` (`src/preview_server.rs`) | `m55c_p1_preview_server_serves_percent_encoded_special_char_media`: verifies `PreviewServer` decodes and serves HTTP `200 OK` with exact payload bytes for `media_url`-encoded filenames containing spaces, `#`, `%`, `?`, and `é` |

*(Steps `S2`–`S6` are pure moves with zero test edits; all pre-existing golden, serde round-trip, validation, runtime, and UI tests passed unchanged.)*

## Driver Gates & Web Player Builds

All 6 implementation steps (`s1`–`s6`) passed per-crate `fmt` + `clippy --all-targets -- -D warnings` + `test` on attempt 1 (zero fix rounds; every step received `Verdict: OK` in `REVIEW.md`), and both workspace CI gates (`g1`, `g2`), both web player builds (`p1`, `p2`), and the release editor perf suite (`perf`) ran inside a dedicated `CARGO_TARGET_DIR` (`/Users/aditya/Documents/Claude Projects/ScormCraft/target/ct-m55c`) and passed on attempt 1.

- **`p1` (`p1-player.log`, after `S1` + review): passed** — `trunk build --release` (`wasm-release`, `1m 00s`) wrote to `target/wt-m55c/target/player-dist`.
- **`g1` (`g1-1.log`, after `S3` + review): passed on attempt 1** — `fmt` passed; `clippy` 0 warnings (`32.67s`); `cargo test --workspace` **5,387 passed; 0 failed; 21 ignored** (`1m 32s` build; all **6 of 6** `m55c_p1_*` tests passed); `layers: ok`; `wasm32` check passed (`18.95s`).
- **`g2` (`g2-1.log`, after `S6` + review): passed on attempt 1** — `fmt` passed; `clippy` 0 warnings (`18.01s`); `cargo test --workspace` **5,387 passed; 0 failed; 21 ignored** (`48.86s` build; all **6 of 6** `m55c_p1_*` tests passed); `layers: ok`; `wasm32` check passed (`8.63s`).
- **`p2` (`p2-player.log`, after `g2`): passed** — `trunk build --release` (`wasm-release`, `1m 24s`) wrote to `target/wt-m55c/target/player-dist`.
- **Release editor perf suite (`perf` — `perf.log`, after `p2`): passed** — fresh `release` profile build (`3m 45s`) into `ct-m55c/release`; `coursecraft-ui-egui` `perf_tests`: **12 passed; 0 failed; 0 ignored** (`1,844` filtered out) in `2.66s` (`neon_bughunt_tests`: `0 passed; 0 failed; 5 filtered out`).

## Measured Performance (`perf.log`) vs. Baseline

`docs/testing/m55c-plan.md` does not define a separate M55c-specific performance baseline; the measured release numbers from `/Users/aditya/Documents/Claude Projects/ScormCraft/target/m55c/perf.log` (freshly compiled from `wt-m55c` into `ct-m55c/release`) are compared below against each stage's budget and the recorded `docs/performance.md` baseline (where recorded). *(The driver ran the `coursecraft-ui-egui` release `perf_tests` suite only; `coursecraft-cli` `big_course` was not part of `perf.log`.)*

| Stage (`perf.log`) | Budget | `docs/performance.md` Baseline (median / p95) | Measured (`perf.log`) | Note |
|---|---|---|---|---|
| `check spelling, open` | `250 ms` | `31 ms` | `38.04 ms` | Pass |
| `check spelling, ignore step` | `33 ms` | `9.5 / 10.0 ms` | `0.45 / 0.61 ms` | Pass (`20 issues`) |
| `idle` (300-slide course) | `16 ms` | `2.1 / 2.2 ms` | `0.41 / 0.42 ms` | Pass |
| `select slide 150` | `33 ms` | `2.1 / 2.1 ms` | `0.67 / 0.82 ms` | Pass |
| `scroll slide list` | `33 ms` | `1.9 / 2.1 ms` | `0.37 / 0.38 ms` | Pass |
| `typing in a text field` | `33 ms` | `2.0 / 2.0 ms` | `0.54 / 0.55 ms` | Pass |
| `first frame` | `500 ms` | `13 ms` | `8.97 ms` | Pass |
| `insert interaction + undo` | `100 ms` | `2.0 / 2.2 ms` | `1.47 / 2.02 ms` | Pass (`8 kinds`) |
| `low-end lite 300 slides` | `33 ms` | — | `15.07 / 35.18 ms` | Test `ok` (`media 4.4 MiB, undo 0.0 KiB`); p95 slightly over `33 ms` |
| `command search 300x50` | `16 ms` | — | `1.75 / 2.66 ms` | Pass |
| `hover preview 300 slides` | `16 ms` | — | `0.51 / 0.54 ms` | Pass |
| `preview_closed_panels` | `16 ms` | — | `0.47 / 0.48 ms` | Pass |
| `type on canvas with spell check` | `33 ms` | `0.42 / 0.44 ms` | `0.81 / 0.84 ms` | Pass |
| `undo / redo move` | `33 ms` | `8.2 / 8.7 ms` (M33 target `≤ 6.5 / 7.5 ms`) | `3.54 / 3.87 ms` | Pass (`30 cycles`) |
| `visit every slide` | `33 ms` | `1.9 / 1.9 ms` | `0.44 / 0.74 ms` | Pass (`rss 288 -> 288 MB`) |
| `visit every slide, real pictures` | `33 ms` | `4.2 / 7.0 ms` | `0.45 / 0.75 ms` | Pass (`rss 292 -> 295 MB, media 0.2 MiB, 1 decoded pictures`) |

## Skipped Steps & Open Concerns

- **Skipped steps (`/Users/aditya/Documents/Claude Projects/ScormCraft/target/m55c/SKIPPED`):**
  - File does **not exist** — zero driver steps were skipped (`s1`–`s6`, `p1`–`p2`, `g1`–`g2`, and `perf` all completed).
- **Review outcomes & open concerns from `/Users/aditya/Documents/Claude Projects/ScormCraft/target/m55c/REVIEW.md` and driver logs:**
  1. **`CHANGELOG.md` left unstaged in the working tree (`REVIEW.md` note on `s1`):** As in M55b, `CHANGELOG.md` has the requested `## Unreleased` bullet in the working tree but was not included in commit `aff712fb` (`s1`). Stage and commit `CHANGELOG.md` before merging or releasing.
  2. **`crates/scorm` keeps its standalone `encode_manifest_href` copy (Part 1, `s1`):** Because `coursecraft-scorm` is standalone at L0 under `cargo xtask layers`, it cannot depend on L1 `coursecraft-course`. Its `encode_manifest_href` remains in `crates/scorm/src/lib.rs` with a comment noting it mirrors `coursecraft_course::percent_encode_url_path` byte-for-byte.
  3. **Harmless duplicate `fn is_true` in `crates/course/src/model/theme.rs` (`REVIEW.md` note on `s3`):** A 3-line private `fn is_true` remains in `crates/course/src/model/theme.rs:219` alongside `pub(super) fn is_true` in `crates/course/src/model/types.rs:929` (non-blocking, zero behavioural impact).
  4. **Sandbox-only `untitled_*` test note in `s1` review (resolved in CI gates):** During the `s1` subagent run and review, 2 unrelated `untitled_*` recovery tests in `coursecraft` failed only because the sandbox blocks PID checks; all workspace tests passed with `0 failed` in `g1` and `g2`.
  5. **Live browser verification of Part 1 media/web-object fetches:** Browser fetching of percent-encoded media (`#`, `%`, `?`, spaces, accents), folder web objects, and packaged file resources was verified by unit tests, `PreviewServer` integration testing, and `wasm-release` builds, not yet clicked through in a live browser.
  6. **`low-end lite 300 slides` p95 (`perf.log`):** Passed (`ok`) with median `15.07 ms` and p95 `35.18 ms` (slightly above the `33 ms` nominal budget, consistent with M55a's `15.05 / 35.71 ms` and M55b's `14.72 / 35.05 ms`).
  7. **Pre-existing `wasm32` compiler warnings (unrelated to M55c):** `g1`, `g2`, `p1`, and `p2` emit the same 15 pre-existing `dead_code` warnings in `coursecraft-playback` on `wasm32-unknown-unknown`.

## Owner Manual Verification Checklist

*(`docs/testing/m55c-plan.md` does not include a separate "Owner's manual checks" section; the checklist below covers the unstaged changelog item, Part 1 browser/desktop verification, and a smoke check of the Part 2 refactored surfaces.)*

- [ ] **Commit `CHANGELOG.md`:** Stage and commit the unstaged `## Unreleased` bullet in `CHANGELOG.md` before merging or releasing.
- [ ] **Web player media & resource URLs with `#`, `%`, `?`, spaces, and accents (Part 1):** Build a test course containing a picture/video/audio file, a packaged file resource, and a folder web object whose names include spaces, `#`, `%`, `?`, and `é` (e.g., `my video #2 100% café.mp4`, `my guide #2.pdf`, `site #1 café/index.html`). Publish to Web (and SCORM) and open in a browser via local preview (`PreviewServer`) and a static web server / LMS; confirm every asset, resource link, and folder web object loads with HTTP `200` and no broken URLs in browser DevTools Network tab, while external `https://...` URLs with `?` and `#` remain unencoded and open normally.
- [ ] **Desktop player media loading with special-character filenames (Part 1):** Open the same published course folder in the desktop `coursecraft-player` and confirm `DesktopMediaSource` still loads literal unencoded filenames containing spaces, `#`, `%`, and `é`.
- [ ] **Part 2 pure-move smoke test (`run/`, `model/`, `validate/`, `properties/`):** Open a rich course in the desktop editor, exercise the Properties inspector across Slide, Shape/Text, Media, Inputs, and Table objects, run Check Course (`validate`), save and reopen the course, and play through navigation, layers, drag-and-drop, and graded questions in Preview to confirm zero behaviour regressions.
