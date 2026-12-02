# M68 Report — Hidden Media and Same-Moment Triggers

**Milestone:** M68 (Hidden media and same-moment triggers: autoplay sees the state triggers set first — done, pending release)  
**Plan:** [`docs/testing/m68-plan.md`](m68-plan.md)  
**Scope:** Runtime-only fix in `coursecraft-logic` (plus `docs/spec/triggers.md`, unit tests, and `CHANGELOG.md`; no course-model change, no new command, no editor UI) across 3 driver steps (`s1`–`s3`): running `timeline_starts` triggers before 0 ms autoplay on slide entry, lightbox open, and layer show; running earlier and same-moment triggers before autoplay cues on ticks of any size; and aligning forward `player_seek` media handling with tick autoplay rules.

## What Shipped Per Step (`s1`–`s3`)

| Step | Plan Step | Status | Summary | Review Verdict |
|---|---|---|---|---|
| **s1** | Step 1 (0 ms starts) | **Done** | **Run `TimelineStarts` triggers before 0 ms autoplay.** Added `autoplay_at_start: bool` to `Fired` and `Player::push_timeline_starts` in `crates/logic/src/run/mod.rs`. Updated `Player::process` to record `(epoch, layer)` for `autoplay_at_start` events and invoke `Player::run_start_autoplay` after the event loop finishes (respecting `!self.st.exited`, matching `epoch`, `base.ms == 0`, or visible layer `clock.ms == 0`). Guarded `Player::start_autoplay` to skip already-tracked media (`media_playback.contains_key`) and start base-layer media as `PausedByTimeline` when `base_timeline_is_paused()`. Replaced eager 0 ms `autoplay` + `push(TimelineStarts)` calls in `enter_slide_inner` (base and restored layers) and `enter_lightbox_slide` (`crates/logic/src/run/navigation.rs`) and `show_layer` (`crates/logic/src/run/layers_states.rs`) with `push_timeline_starts`, preserving `revisit: resume` behaviour when restored clocks are past 0 ms. Updated `docs/spec/triggers.md` Media section and added 7 `m68_s1_*` tests. | `OK` *(no changes needed)* |
| **s2** | Step 2 (ticks) | **Done** | **Run earlier and same-moment triggers before autoplay on ticks.** Extracted `Player::process_with_budget` (keeping `Player::process` as a wrapper so multiple `process` passes in one input share `MAX_EVENTS_PER_INPUT`), added `AdvanceOutcome` (`Completed(Clock)` / `Aborted`) and `stop_media_whose_window_ended`, and updated `Player::advance` (`crates/logic/src/run/mod.rs`) to keep the fast path when no autoplay cues are crossed and walk crossed moments in time order (`TimelineReaches`, entrance `AnimationCompletes`, autoplay cues) when autoplay cues are crossed, aborting on slide jump, exit, layer hide, or non-seek timeline pause. Updated `handle_into_inner` (`Input::Tick`), `Player::tick` (snapshotting `visible_layers_before`), `seek_base`, and `seek_layer` to share the event budget and handle `AdvanceOutcome::Aborted`. Updated `docs/spec/triggers.md` and added 7 `m68_s2_*` tests. In review, fixed two bugs in `crates/logic/src/run/mod.rs` (preserving live `paused` state returned by `advance` in `seek_base`/`seek_layer`, and emitting `Event::TimelineEnds` on `if paused_now` early return when `t >= duration`) and added 2 regression tests (`+2` tests). | `FIXED` *(2 bugs fixed in `run/mod.rs`: stale `paused` flag on seek & dropped `TimelineEnds` when pausing at `duration`; +2 review regression tests)* |
| **s3** | Steps 2–3 (forward seek, spec & changelog) | **Done** | **Align forward seek media with tick autoplay rules; finalize spec and changelog.** Updated `seek_base`, `seek_layer`, and `seek_media` in `crates/logic/src/run/mod.rs` to pass `old` into `seek_media`, skipping untracked (`state.is_none()`) autoplay objects on forward/in-place seeks (`position >= old`) without writing Lottie `media_clocks` so `seek_media` never starts media that `advance` or 0 ms entry judged hidden (while preserving backward seeks, trimmed clips, and `PausedAtCue` behaviour). Finalized the **Hidden media do not autoplay** bullet in `docs/spec/triggers.md` (Media section) covering entry, ticks, forward seek, post-cue show, and "state change never stops already-playing media". Added the plain-words `**Player**` Unreleased bullet in `CHANGELOG.md` (left unstaged for owner commit per driver design) and added 8 `m68_s3_*` tests. | `OK` *(no changes needed)* |

## Test Coverage (`M68-01`–`M68-24`, 24 New Tests)

All 24 new tests live in `coursecraft-logic` (`crates/logic/src/tests.rs`).

| ID | Step | Crate / File | Coverage |
|---|---|---|---|
| `M68-01` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_timeline_starts_showing_hidden_0ms_video_starts_it`: `timeline_starts` trigger showing a hidden 0 ms autoplay video starts playback (`Media { Play }`, `is_media_playing`) |
| `M68-02` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_timeline_starts_hiding_visible_0ms_audio_prevents_autoplay`: `timeline_starts` trigger hiding a visible 0 ms autoplay audio prevents `Media { Play }` |
| `M68-03` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_layer_timeline_starts_controls_0ms_autoplay`: layer `timeline_starts` triggers show hidden 0 ms layer video (starts) and hide visible 0 ms layer audio (silent) |
| `M68-04` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_lightbox_timeline_starts_controls_0ms_autoplay`: lightbox `timeline_starts` triggers control 0 ms autoplay on lightbox open |
| `M68-05` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_chained_trigger_at_timeline_starts_controls_0ms_autoplay`: chained `timeline_starts` → `set_variable` → `variable_changes` → `change_state` runs before 0 ms autoplay |
| `M68-06` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_timeline_starts_jump_skips_old_slide_0ms_autoplay`: `timeline_starts` slide jump cancels old slide's 0 ms autoplay |
| `M68-07` | s1 | `coursecraft-logic` (`src/tests.rs`) | `m68_s1_resumed_slide_past_zero_does_not_replay_0ms_autoplay`: `revisit: resume` returning to a slide with clock past 0 ms neither re-fires `timeline_starts` nor replays 0 ms autoplay |
| `M68-08` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_tick_trigger_before_cue_shows_hidden_video`: trigger at 1000 ms showing hidden video with `start_ms: 2000` starts it identically for `Tick(3000)` and `Tick(1500)`×2 |
| `M68-09` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_tick_trigger_before_cue_hides_visible_audio`: trigger at 1000 ms hiding visible audio with `start_ms: 2000` keeps it silent for both `Tick(3000)` and `Tick(1500)`×2 |
| `M68-10` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_same_ms_trigger_runs_before_autoplay`: triggers at 2000 ms run before 2000 ms autoplay cues for both `Tick(2000)` and `Tick(3000)` (hidden video starts; visible audio stays silent) |
| `M68-11` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_trigger_jump_stops_advance_walk`: trigger at 1000 ms jumping to `s2` aborts `advance` before `s1`'s 2000 ms autoplay cue (`s2` starts at 0 ms) |
| `M68-12` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_trigger_pause_timeline_stops_later_autoplay`: `pause_timeline` at 1000 ms halts `Tick(3000)` at 1000 ms without starting 2000 ms video; resuming and ticking starts it |
| `M68-13` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_long_tick_preserves_paused_at_cue_video`: long tick crossing a trigger and later autoplay cue keeps an already `PausedAtCue` video held at its cue |
| `M68-14` | s2 | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_lottie_autoplay_after_trigger_has_right_elapsed_clock`: hidden Lottie shown at 1000 ms with `start_ms: 2000` reaches `media_clock_ms == Some(1000)` after both `Tick(3000)` and `Tick(1500)`×2 |
| `M68-15` | s2 *(review)* | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_seek_preserves_pause_timeline_trigger_before_autoplay`: forward `PlayerSeek(3000)` crossing `pause_timeline` at 1000 ms keeps `paused: true` on both base and seekable layer clocks (and marks base media `PausedByTimeline`) |
| `M68-16` | s2 *(review)* | `coursecraft-logic` (`src/tests.rs`) | `m68_s2_pause_at_timeline_duration_still_fires_timeline_ends`: `pause_timeline` coinciding with `duration_ms` (`2000 ms`) still emits `TimelineEnds` and runs its trigger |
| `M68-17` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_trigger_before_cue_shows_hidden_video`: `PlayerSeek(3000)` after 1000 ms show trigger starts 2000 ms hidden video (`Media { Play }` before `MediaSeek(1000)`), matching `Tick(3000)` and `Tick(1500)`×2 |
| `M68-18` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_trigger_before_cue_hides_visible_audio`: `PlayerSeek(3000)` after 1000 ms hide trigger emits neither `Media { Play }` nor `MediaSeek` for 2000 ms audio |
| `M68-19` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_trigger_after_cue_showing_hidden_video_does_not_start_it`: showing a hidden video *after* its cue (`start_ms: 1000`, shown at 2000 ms; and `start_ms: 0`, shown at 1000 ms) does not start it on `PlayerSeek`, `Tick(3000)`, or `Tick(1500)`×2 |
| `M68-20` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_same_ms_trigger_runs_before_autoplay`: forward `PlayerSeek(3000)` executes 2000 ms show/hide triggers before 2000 ms autoplay cues (hidden video plays and seeks to 1000 ms; hidden audio stays silent) |
| `M68-21` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_jump_stops_old_slide_autoplay`: `PlayerSeek(3000)` crossing a 1000 ms slide jump aborts before old slide's 2000 ms autoplay and emits no `Media { Play }` or `MediaSeek` for it |
| `M68-22` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_on_seekable_layer_matches_ticks`: forward `PlayerSeek(3000)` on a seekable layer (`allow_seek: "yes"`) honours 1000 ms show/hide triggers before 2000 ms layer autoplay |
| `M68-23` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_forward_seek_lottie_has_right_clock_and_hidden_stays_none`: forward `PlayerSeek(3000)` sets `media_clock_ms == Some(1000)` for shown Lottie and leaves hidden Lottie at `None` |
| `M68-24` | s3 | `coursecraft-logic` (`src/tests.rs`) | `m68_s3_state_change_to_hidden_never_stops_already_playing_media`: hiding an already-playing 0 ms audio at 1000 ms changes its state to `"hidden"` without emitting `Stop` or `Pause` |

**Existing tests modified:** **None (`0`).** Every pre-existing test in `coursecraft-logic` and across the workspace passed unchanged.

## Driver Gates & Web Player Build

All 3 steps (`s1`–`s3`) ran in a dedicated `CARGO_TARGET_DIR` (`/Users/aditya/Documents/Claude Projects/ScormCraft/target/ct-m68`) with per-crate `fmt` + `clippy --all-targets -- -D warnings` + `test` after implementation and after review fixes, followed by the full workspace CI gate (`g1`), `wasm-release` web player build (`p1`), and release editor perf suite (`perf`):

- **Per-step checks (`s1`–`s3`, `coursecraft-logic`):**
  - `s1` (`s1-check1.log`): `cargo fmt`, `cargo clippy -p coursecraft-logic --all-targets -j 4 -- -D warnings` (0 warnings), `cargo test -p coursecraft-logic -j 4`: **408 passed; 0 failed; 0 ignored** (384 unit + 24 integration: 3 `h7_video_revisit`, 8 `m27_reference_edges`, 13 `neon_bughunt_tests`; `7` `m68_s1_*` tests). Review verdict: `OK`.
  - `s2` (`s2-check1.log` → `s2-review-check.log`): initial pass **415 passed; 0 failed; 0 ignored** (391 unit + 24 integration; `14` `m68_*` tests); post-review (`FIXED`) **417 passed; 0 failed; 0 ignored** (393 unit + 24 integration; `16` `m68_*` tests; `cargo fmt --check` and `clippy` clean with 0 warnings).
  - `s3` (`s3-check1.log`): `cargo fmt`, `cargo clippy -p coursecraft-logic --all-targets -j 4 -- -D warnings` (0 warnings), `cargo test -p coursecraft-logic -j 4`: **425 passed; 0 failed; 0 ignored** (401 unit + 24 integration; all `24` `m68_*` tests). Review verdict: `OK`.
- **Full workspace CI gate (`g1` — `g1-1.log`, after `s3` + review): passed on attempt 1**
  - `cargo fmt --all --check`: passed.
  - `cargo clippy --workspace --all-targets -- -D warnings`: passed with 0 warnings (`16.92s`).
  - `cargo test --workspace`: **5,599 passed; 0 failed; 22 ignored** (`43.95s` build; all **24 of 24** `m68_*` tests passed).
  - `cargo xtask layers`: `layers: ok`.
  - `cargo check --target wasm32-unknown-unknown` (all 20 wasm crates): passed (`8.93s`; 15 pre-existing `dead_code` warnings in `coursecraft-playback`, unrelated to M68).
- **Web player build (`p1` — `p1-player.log`, `cargo xtask build-player`):**
  - `trunk build --release --dist /Users/aditya/Documents/Claude Projects/ScormCraft/target/wt-m68/target/player-dist`: **passed** (`48.31s` `wasm-release` compile, `✅ success`; same 15 pre-existing `coursecraft-playback` `dead_code` warnings).
- **Release editor perf suite (`perf` — `perf.log`, after `p1`):**
  - `cargo test --release -p coursecraft-ui-egui perf_tests -- --ignored --nocapture --test-threads=1`: **passed** — `release` profile build (`1m 57s`) into `ct-m68/release`; `coursecraft-ui-egui` `perf_tests`: **12 passed; 0 failed; 0 ignored** (`1,880` filtered out) in `1.45s` (`neon_bughunt_tests`: `0 passed; 0 failed; 5 filtered out`).

## Measured Performance (`perf.log`) vs. Baseline

`docs/testing/m68-plan.md` does not define an M68-specific numeric baseline; it requires the release `coursecraft-ui-egui` `perf_tests` gate. The real numbers measured in `/Users/aditya/Documents/Claude Projects/ScormCraft/target/m68/perf.log` are compared below against each stage's budget and the recorded `docs/performance.md` baseline (where recorded). Every stage passed within budget. *(Only the `coursecraft-ui-egui` release `perf_tests` suite was run in `perf.log`; `coursecraft-cli` `big_course` was not part of the M68 gate.)*

| Stage (`perf.log`) | Budget | `docs/performance.md` Baseline (median / p95) | Measured (`perf.log`) | Note |
|---|---|---|---|---|
| `check spelling, open` | `250 ms` | `31 ms` | `19.26 ms` | Pass |
| `check spelling, ignore step` | `33 ms` | `9.5 / 10.0 ms` | `0.24 / 0.33 ms` | Pass (`20 issues`) |
| `idle` (300-slide course) | `16 ms` | `2.1 / 2.2 ms` | `0.22 / 0.23 ms` | Pass |
| `select slide 150` | `33 ms` | `2.1 / 2.1 ms` | `0.36 / 0.45 ms` | Pass |
| `scroll slide list` | `33 ms` | `1.9 / 2.1 ms` | `0.19 / 0.21 ms` | Pass |
| `typing in a text field` | `33 ms` | `2.0 / 2.0 ms` | `0.33 / 0.35 ms` | Pass |
| `first frame` | `500 ms` | `13 ms` | `4.77 ms` | Pass |
| `insert interaction + undo` | `100 ms` | `2.0 / 2.2 ms` | `0.83 / 1.08 ms` | Pass (`8 kinds`) |
| `low-end lite 300 slides` | `33 ms` | — | `7.90 / 25.54 ms` | Pass (`media 4.4 MiB, undo 0.0 KiB`) |
| `command search 300x50` | `16 ms` | — | `0.94 / 1.39 ms` | Pass |
| `hover preview 300 slides` | `16 ms` | — | `0.27 / 0.29 ms` | Pass |
| `preview_closed_panels` | `16 ms` | — | `0.25 / 0.27 ms` | Pass |
| `type on canvas with spell check` | `33 ms` | `0.42 / 0.44 ms` | `0.41 / 0.43 ms` | Pass |
| `undo / redo move` | `33 ms` | `8.2 / 8.7 ms` (M33 target `≤ 6.5 / 7.5 ms`) | `1.84 / 2.07 ms` | Pass (`30 cycles`) |
| `visit every slide` | `33 ms` | `1.9 / 1.9 ms` | `0.24 / 0.40 ms` | Pass (`rss 292 -> 292 MB`) |
| `visit every slide, real pictures` | `33 ms` | `4.2 / 7.0 ms` | `0.25 / 0.40 ms` | Pass (`rss 294 -> 294 MB, media 0.2 MiB, 1 decoded pictures`) |

## Skipped Steps & Open Concerns

- **Skipped steps (`/Users/aditya/Documents/Claude Projects/ScormCraft/target/m68/SKIPPED`):**
  - File does **not exist** — zero steps were skipped (`s1`, `s2`, `s3`, `g1`, `p1`, and `perf` all completed and passed).
- **Review outcomes & open concerns from `/Users/aditya/Documents/Claude Projects/ScormCraft/target/m68/REVIEW.md` and driver logs:**
  1. **No open code defects in `REVIEW.md`:** `s1` and `s3` passed review with no changes (`Verdict: OK`). Both findings from `s2`'s review (`Verdict: FIXED`) were resolved and regression-tested before `s3`:
     - `seek_base` and `seek_layer` had overwritten `next.paused`/`moved.paused` with the pre-seek `paused` flag, discarding `PauseTimeline`/`ResumeTimeline` triggers run inside `advance`; fixed by returning the live `paused` flag from `advance` (verified by `m68_s2_seek_preserves_pause_timeline_trigger_before_autoplay`).
     - `advance`'s `if paused_now` early return set `ended: true` at `t >= duration` without emitting `Event::TimelineEnds`; fixed to push `TimelineEnds` with `hide_after` (verified by `m68_s2_pause_at_timeline_duration_still_fires_timeline_ends`).
  2. **`CHANGELOG.md` is unstaged in the working tree:** Per `m68-plan.md`, the driver's `git add` leaves `CHANGELOG.md` out. The plain-words `**Player**` bullet under `## Unreleased` is already written in `CHANGELOG.md` (lines 7–8) and awaits hand review and commit by the owner.
  3. **Pre-existing `wasm32` compiler warnings (unrelated to M68):** `g1` (`cargo check --target wasm32-unknown-unknown`) and `p1` (`trunk build --release`) emit the same 15 pre-existing `dead_code` warnings in `coursecraft-playback`.
  4. **`docs/roadmap.md` unchanged:** `docs/roadmap.md` does not have an M68 section, so it was not modified.

## Owner Manual Verification Checklist

`docs/testing/m68-plan.md` does not include a separate manual-test section (the change is runtime-only and covered by unit tests, CI, and the web player build), but the following hand checks close out release readiness:

- [ ] **Review and commit `CHANGELOG.md`:** Check the unstaged `**Player**` bullet under `## Unreleased` in `CHANGELOG.md` and commit it by hand (left unstaged by the driver per `m68-plan.md`).
- [ ] **Spot-check 0 ms start triggers in Preview / published web player:** On a slide (and a layer or lightbox) with a `timeline_starts` trigger that shows a hidden 0 ms autoplay video and another that hides a visible 0 ms autoplay audio, confirm the shown video starts and the hidden audio stays silent.
- [ ] **Spot-check delayed cues during playback and forward seekbar scrubbing:** On a slide with a 1000 ms trigger showing a hidden 2000 ms autoplay video (and hiding a visible 2000 ms audio), confirm normal playback and scrubbing forward past 2000 ms both start the shown video (at the right offset) and keep the hidden audio silent.
- [ ] **Spot-check post-cue show and hiding playing media:** Confirm scrubbing past a hidden clip's start time into a later show trigger does not start it, and hiding an already-playing clip keeps it playing until `pause_media` or `stop_media`.
