# M69 Report — Track A, Phase 3 (S10–S12)

**Milestone:** M69 (open items from the 0.8.1/0.8.2 reviews)
**Plan:** [`docs/testing/m69-plan.md`](m69-plan.md) — Steps S10, S11 and S12.
**Branch:** `m69-open-items` (Track A). S1, S2 item 5 and S9 were merged into the integration branch earlier; this report covers the rest of Track A.
**Flow:** Neon (Gemini 4 Neon High) planned and reviewed every step; Hydrogen (Gemini 4 Hydrogen Medium) implemented and fixed review findings; Claude ran the gate, fixed gate failures, and committed.

## What shipped per step

| Step | Items | Commits | Summary | Review verdict |
|---|---|---|---|---|
| **S10** | 22, 23, 24a, 25, 26, 27 | `faa0c3b`, `f3bdcc3`, `41815c9` | Course, Player and Quiz settings items open their Course Settings tab directly; desktop-only menu and ribbon items are disabled with reasons on web; Publish is visible on web; `Ctrl+Alt+N` New Course on web with an AltGr guard and focus suppression; web startup theme follows System; one-time dismissible download-save notice on the first browser save; Insert › Symbol has 60 bundled-font symbols in 4 groups; Escape in inline text editing keeps typed text in one undo step and keeps the object selected. | **OK** after two rounds of review fixes |
| **S11** | 30, 31, 32, 33, 35, 36, 38 | `8363faf`, `7bdb155` | Quiet and danger hover styles for quiet/destructive buttons, `+ Add` buttons, layer-bar pills and Delete actions; `Grab` cursors on draggable rows and resize cursors on table borders; hover and pressed fills on scene, bank, map and Media Library rows; light-mode active dock tabs lighter than the strip; disabled reasons on empty Outline and Edit-State Icon dialogs; empty-state notes (filtered Built-in variables, filtered Media Library, Spell suggestions, Preview Effect log, Course Map); selected state on Flip H/V, Zoom presets, Spell suggestions and Table Margins. | **FIXES REQUIRED** (5) → fixed in `7bdb155` → **OK** |
| **S12 A** | 34, 37 | `3805a9d` | 260 px inspector: media/web URL errors on their own indented row (`inspector_error_row`), Trim split into Trim start / Trim end, Timer Style and Size on separate rows, Opacity/Volume sliders sized so the value stays inside the row, Web Source row wraps. All duration fields (slide, transition, motion path, layer, timer, animation, ribbon gallery, timeline) show and edit seconds (`5.0 s`, `0.25 s`) and store `u32` ms; time-position fields (cues, triggers) stay in ms. | see S12 |
| **S12 B** | 40 (13 fixes) | `9fd70d4` | States "Initial" pill accent; no empty bottom-tab frame in dock mode; validation chip shows its open state; Triggers own-row highlight without double wash, plus pressed state; File page nav disabled/pressed/selected-hover states and active bar; Dismiss `×` on finished export banners; "Checking for updates…" when a check is already running; invalid variable rename reports an error; eyedropper takes one screenshot on entry (again only on viewport or revision change), right-click cancels, loupe hint; New Slide and Preview carets disabled in Master View with a reason; Table inspector with no cell shows "—" and disables row/column controls; Media Library delete toast with counts (`I18N.trn`); floating panels have a 240×160 minimum size. | see S12 |
| **S12 fixes** | — | `3d664f1`, `66d53fc` | Right-click cancel of the eyedropper now swallows the trailing right-button release (it opened the canvas context menu and cleared the selection); its test has a positive control. Positive overflow in `secs_to_clamped_ms` clamps to the range end. | **FIXES REQUIRED** (1) → re-review **FIXES REQUIRED** (test had no positive control) → **OK** |

## Gate fixes made by the orchestrator

- S11: `show_layer_row` exceeded clippy `cognitive_complexity` (26/25); the cursor choice moved into `set_layer_row_cursor`.
- S12 A: `duration_ms_drag_sized` took `impl Into<Vec2>` where `[f32; 2]` was needed; unused `DragValue` import removed; Opacity "100%" label and Web "Folder" overflowed at 260 px (fixed with `add_inspector_slider` and a wrapped row); the 260 px test now docks the inspector at its real minimum width.
- S12 B: `EditorApp::handle_request` exceeded `cognitive_complexity` (26/25); the update-check branch moved into `check_for_updates`. The disabled caret first replaced its accessible name with the disabled reason, which failed the UI/UX sweep (28 hit-target findings) and a toolbar test; the caret now keeps its name and shows the reason only on hover. The old test `preview_menu_and_toolbar_caret_share_items_shortcuts_and_disabled_reasons` now checks the disabled caret in masters instead of a menu of disabled items.

## Tests

| File | New tests |
|---|---|
| `crates/ui-egui/src/m69_s10_tests.rs` | 8 |
| `crates/ui-egui/src/m69_s11_tests.rs` | 9 |
| `crates/ui-egui/src/m69_s12_tests.rs` | 12 |
| `apps/coursecraft/src/updates.rs` | 1 (`request_check_reports_already_checking_while_in_flight`) |

Existing tests updated for intended behaviour changes: duration inputs typed in seconds (`fix_c_fields_tests.rs`, `walkthrough_tests.rs`, `tests.rs` timer), Trim start / Trim end labels and a cue-list scroll (`tests.rs`), the masters Preview caret (`toolbar_menu_tests.rs`), and S10/S11 label and menu changes.

**Final gate on `3d664f1`:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (5,682 passed, 0 failed), `cargo xtask layers`, `cargo xtask wasm` — all pass. `66d53fc` is test-only: fmt, clippy and the eyedropper tests pass.

## Open notes (not blocking)

- In a 260 px inspector, a `px` drag value in a paired row is cut at the row edge. This follows the inspector rule for too-wide controls and is outside item 34.
- Item 40 visual fixes 1, 4 and 5 (States pill, Triggers row, File page nav) have no dedicated unit tests; the S12 test list did not ask for them.
- The eyedropper does not re-capture on canvas zoom while picking (the key is viewport size and course revision, as the plan says).
- `floating_panel_respects_min_width` checks the opening size; it does not drag the window below 240×160.
- The Media Library delete-confirm body text (`Delete {n} files? This cannot be undone.`) is older code and not yet through `tl!`.
