# M55a plan: Leaner code base (refactor from the Carbon review)

Source: section 4 "Leaner Code Base / Refactor Plan" of the Gemini 4 Carbon code review of 2026-11-29 (`Output/carbon-review-2026-11-29.md`). Items are summarised below; read the full text of each item in that file.

> **Reviewer notes (override the plan):**
> - **Zero behaviour change.** This milestone only removes dead code, merges duplicates and moves code between files. No new features, settings, UI, commands or runtime behaviour. If a merge would change behaviour anywhere (an error message, an edge case, a file format byte), keep the existing behaviour of the caller that users see, and say so in the step notes.
> - The review is not proven, and M52–M54 plus Luca's PR #18 (pure-Rust video, .story import, icons, tables) have changed the code since. **Before every item, confirm it in the current code.** Line numbers and sizes have moved. If an item is wrong, already done, or no longer applies, skip it and say so in the step notes and the report. Never delete something that has a caller.
> - Every existing test must keep passing unchanged, except tests that only exercise code this milestone deletes (delete those with the code) and the R-05 test fixes. Do not weaken any assertion. Moving tests between files is fine.
> - **Do not touch these files at all** (another milestone, M55b, is changing them in parallel): `crates/logic/src/run.rs`, `crates/logic/src/lib.rs`, `crates/scorm/**`, `apps/coursecraft-player/src/web_object.rs`, `crates/course/src/model.rs`, `crates/course/src/validate.rs`, `crates/ui-egui/src/properties.rs`, `docs/spec/triggers.md`, `docs/spec/course-model.md`. The splits of `run.rs`, `model.rs`, `validate.rs` and `properties.rs` from section 4.3 are **out of scope** here and come in a later part. If an item (for example M-03 path validation in `model.rs`/`validate.rs`) needs one of these files, do only the parts outside them and note what was left.
> - Keep all CourseCraft rules: never crash (no unwrap/expect/panic in non-test code), everything is a command, one runtime, layering (`cargo xtask layers`; register any new crate in `xtask/src/main.rs`; prefer no new crates), wasm stays working for L0–L5, clean-room.
> - Public APIs used by other crates keep their paths: when splitting a file into submodules, re-export with `pub use` so no caller outside the crate changes.
> - Dependencies: use only what is already in `Cargo.lock` / `[workspace.dependencies]` (we run offline). For R-04, `getrandom 0.4` and `base64` are already in the lock file; confirm before switching.
> - File splits are pure moves: cut and paste whole items, fix `use` lines and visibility (`pub(crate)`/`pub(super)`), nothing else. One file per step at most for the big ones.
> - Aim for 12–16 steps. Gates per `_orch.md`.

## Group A: remove dead code and duplicates (section 4.1)

- **R-01:** delete the unused `PlayerSession`, `ReportingHost` and `XapiConnecting` in `apps/coursecraft-player/src/session.rs` and their tests; move the one used helper (`sequence_input`) next to its caller; change `pub mod` to `mod` in the player binary's `main.rs` so the compiler reports future dead code. Confirm nothing else (including wasm-only code under `cfg(target_arch = "wasm32")`) uses them; build the web player (`player_build`) after this step.
- **R-02:** delete `show_states_section` in `crates/ui-egui/src/states.rs` if it still has no caller, the unused `LAYERS_STRIP_HEIGHT` in `canvas.rs`, and `apps/coursecraft/src/system_fonts.rs` if still unused.
- **R-03:** replace `#[allow(dead_code)] mod delta;` in `crates/engine/src/lib.rs` with `#[cfg(test)]` on the test-only items; delete the dead pptx fields (`offset_x`, `offset_y`, `aspect_ratio_mismatch`, `SkipKind::AspectRatioMismatch`) if they are really always zero/never built, and the dead `fnv1a64` fallback in `crates/format/src/folder.rs`.
- **R-04:** `getrandom` 0.3 → workspace version in `crates/control`; replace hand-rolled base64 in `crates/control`, `crates/ai`, and the MCP tests with the `base64` workspace crate. Output bytes must be identical (standard alphabet, padding as before); add a test comparing old and new on a few inputs before deleting the old code.
- **R-05:** fix the vacuous test assertions listed in the review and remove the duplicate 18-slide rasterisation in `apps/coursecraft-cli/tests/bughunt_m26_a13_fidelity.rs` only where `pptx_fidelity.rs` checks the same thing at least as strictly. A fixed assertion that now fails means a real bug: do not fix the bug here; mark the test `#[ignore = "BUG: ..."]` and list it in the report.

## Group B: merge duplicates (section 4.2)

- **M-01:** one shared set of `StrictScorm12` / `StrictScorm2004` / `StrictLrs` adapters in `coursecraft-lms` (behind a feature or `pub mod test_support`, whichever keeps layering clean), used by `crates/engine/src/pretend_lms.rs` and the tests.
- **M-02:** M52 (B-06, B-20) and M54 (I-18) already fixed some save paths. Confirm what duplication is left between `apps/coursecraft-cli/src/lib.rs`, `batch.rs`, `crates/control/src/host.rs` and `apps/coursecraft/src/files.rs`. Merge only the open/save/contained-media-read core into `coursecraft-format` (native-only, `cfg(not(target_arch = "wasm32"))`), keep every caller's error messages and the desktop retry reporting. The `io_fixes` tests and the M52/M54 save tests must pass unchanged. If this turns out large, split it into two steps.
- **M-03:** merge the duplicate percent-encode/decode helpers, the ISO-8601 duration parser in `crates/strict-lms`, `ControlHost` boilerplate, and the copy-pasted SCORM publish blocks in `xtask/src/main.rs`. For `is_safe_relative_path`: keep one shared function in the lowest crate that layering allows, but do not edit `crates/course/src/model.rs` or `validate.rs` in this milestone (see notes); the `strict-lms` copy missing the Windows drive-colon check is a real bug: fix it with a test.
- **M-04:** merge the three XLIFF run-rebuild blocks into `apply_parsed_text_to_runs`, the two trigger-reference walkers and `kind_prefix` matches in `crates/engine` (the missing `Timer.<id>.Remaining` in one walker is a real gap: keep the more complete behaviour and add a test), and share master→base→layers traversal between `crates/render/src/compose.rs` and `crates/ui-egui/src/canvas.rs` only if it is a clean, behaviour-identical merge; otherwise skip that part and say why.

## Group C: editor state structure (section 4.4 step 3)

- `UiState` in `crates/ui-egui/src/lib.rs`: M54 I-01 and M53 B-30 now reset per-project fields one by one in `Editor::replace_course`. Split `UiState` into session preferences and a per-project `CourseUiState: Default` so `replace_course` resets the project part in one assignment. All M54 I-01 and M53 B-30 tests must pass unchanged. If the split would touch `properties.rs` (out of scope), keep those fields where they are and note it.

## Group D: split big files (section 4.3, part 1)

Pure moves, one file per step, `pub use` re-exports, no logic changes:

1. `crates/ui-egui/src/canvas.rs` → `canvas/` submodules as suggested.
2. `crates/ui-egui/src/lib.rs` → extract `shortcuts.rs` and `requests.rs` (and `ui_state.rs` from group C).
3. `crates/pptx/src/lib.rs` → submodules as suggested.
4. `crates/render/src/paint.rs` → `paint/` submodules as suggested.
5. `apps/coursecraft/src/main.rs` → `desktop_app.rs`, `wasm_app.rs`, `control_adapter.rs` along the existing `cfg` seams. Build the web editor/player (`player_build`) after this step.

Optional, only if time allows and done as its own step: split `crates/ui-egui/src/tests.rs` by feature area (pure moves).

## Report

The report lists, per item: done / partly done / skipped (with reason), lines removed, and any real bug found (with its `#[ignore]` test).
