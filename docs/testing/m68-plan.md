# M68 plan: hidden media and same-moment triggers (autoplay sees the state triggers set first)

Source: Neon's review of Luca's PR #22 follow-ups (`target/pr22b-check/neon-review.md`, problem 4),
deferred when those were merged on 2026-12-02. The owner asked for it on 2026-12-02.

Base: `main` with the PR #22 follow-ups merged ("Hidden media stay silent", `Object::start_state`,
the timeline eye fixes). Runtime only: `crates/logic`, plus `docs/spec/triggers.md`, tests and
`CHANGELOG.md`. No course-model change, no new command, no editor UI.

> **Reviewer notes (override the plan):**
> - **Confirm every item in the current code first.** References below were checked on 2026-12-02
>   and may have moved.
> - Smallest safe change. Keep every CourseCraft rule: never crash (no unwrap/expect/panic in non-test
>   code; input-derived numbers are hostile), one runtime (all of this is `coursecraft-logic`),
>   layering (`cargo xtask layers`), wasm stays working (build the web player at the end).
> - **Nothing else may change.** Courses with no state-changing trigger at the same moment as an
>   autoplay cue must produce exactly the same effects, in the same order, as today. Existing logic
>   tests must pass unchanged; if one has to change, stop and explain why in the report.
> - Runtime behaviour change → `docs/spec/triggers.md` (Media section) in the same step.
>   `CHANGELOG.md` line under "Unreleased", in plain words, committed by hand (the driver's `git add`
>   leaves CHANGELOG.md out).
> - Every step adds tests that would fail without it. Dependencies: only what is already in `Cargo.lock`.

## Today (confirmed 2026-12-02)

Media with `autoplay: true` start when their timeline reaches `timing.start_ms`, unless their state
is `hidden` at that moment (`start_autoplay` and the autoplay scan in `crates/logic/src/run/mod.rs`).
But *when* "that moment" is checked depends on how the clock got there:

1. **Slide, lightbox and layer start (0 ms).** `enter_slide_inner` (`run/navigation.rs` ~238),
   `open_lightbox` (~459) and `show_layer` (`run/layers_states.rs` ~137) call `self.autoplay(.., 0, ..)`
   *before* they queue `Event::TimelineStarts`. So a "when the timeline starts → change state of
   video to normal" trigger does not start a hidden 0 ms video, and a "→ change state to hidden"
   trigger runs only after `Media { Play }` was already sent.
2. **Ticks.** `advance` (`run/mod.rs` ~3225) queues every `Event::TimelineReaches` the tick crossed,
   then starts every autoplay cue it crossed in the same loop, and only afterwards does `process` run
   the queued triggers. So with a trigger at 1000 ms that shows a hidden video whose cue is at 2000 ms,
   `Tick(1500)` + `Tick(1500)` starts the video, but one `Tick(3000)` does not (it checks the state
   from before the 1000 ms trigger). Frame rate changes the result.
3. **Forward seek.** `PlayerSeek` (`run/mod.rs` ~3447) calls `advance` (stale state), then `process`
   (triggers change state), then `seek_media`, which starts a newly visible clip (because it has no
   playback state yet) but leaves a newly hidden clip playing (because `advance` already started it).
   A third, different result.

## Design (decided)

- **The rule:** an autoplay cue at time T sees the object's state after every trigger whose timeline
  moment is at or before T has run. `TimelineStarts` counts as 0 ms. At the same moment, triggers run
  first, then autoplay. The result is the same for any tick size, for one long tick, and for a forward
  seek that lands past T.
- **A state change never stops media that is already playing** (unchanged; write it down in the spec).
  Hiding a playing video with `change_state` keeps it playing; `stop_media`/`pause_media` stop it.
  Showing a hidden media object after its cue has passed does not start it (unchanged).
- **How (suggested, the planner may pick a simpler equal one):** in `advance`, walk the crossed moments
  in time order (the reach points and the autoplay `start_ms` values together), and before each
  autoplay cue run the triggers queued for earlier or equal moments (`process` on the queue so far),
  stopping if a trigger jumps slide, exits, or pauses/ends the timeline (respect `epoch`/`exited` the way
  seek already does). For 0 ms starts, queue and process `TimelineStarts` before calling `autoplay`.
  For seek, make `advance` and `seek_media` agree (after the change, `advance` already starts the right
  clips, so `seek_media` must not start a clip whose cue `advance` crossed and judged hidden).
- Keep event and effect order identical when no state-changing trigger shares a moment with an
  autoplay cue (see reviewer notes). Watch `AnimationCompletes`, media `Stop` at `end_ms`, Lottie
  `media_clocks`, cue points (`PausedAtCue`) and `revisit: resume` restored clocks (a restored clock
  past 0 must still not replay start cues).

## Steps

1. **0 ms starts:** slide entry, lightbox and layer show run `TimelineStarts` triggers before the 0 ms
   autoplay. Tests: a TimelineStarts trigger that shows a hidden 0 ms video starts it; one that hides a
   visible 0 ms audio stops it from starting; same on a layer and a lightbox; a resumed slide (clock past
   0) still does not replay.
2. **Ticks and seek:** `advance` runs earlier triggers before each autoplay cue; seek agrees.
   Tests: trigger at 1000 ms shows a hidden video with cue 2000 ms → started after `Tick(3000)`, after
   `Tick(1500)`×2, and after `PlayerSeek(3000)`; the same three for a trigger that hides a visible clip
   (never starts); a trigger at 1000 ms that jumps to another slide stops the walk (no autoplay from the
   old slide); a trigger at the same ms as the cue runs first; a long tick crossing a `PausedAtCue` cue
   behaves as today; Lottie clock starts at the right elapsed time.
3. **Spec and changelog:** `docs/spec/triggers.md` Media section states the rule and the
   "state change never stops playing media" line; `CHANGELOG.md` Unreleased line.

## Gates

`cargo xtask ci`, the release perf tests (`cargo test --release -p coursecraft-ui-egui perf_tests --
--ignored --nocapture --test-threads=1`), and `cargo xtask build-player`.

## Report

`docs/testing/m68-report.md`: what changed, every test added, and any existing test that had to change
(with why).
