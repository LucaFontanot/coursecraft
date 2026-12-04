# M74 plan: gradient eyedropper (#26), seek bar on a new slide, imported audio stopping early (#25)

Source: the owner's own testing on 2026-12-04, and GitHub issues #26 and #25 (both from
apomultimedia70). Base: `main` at v0.8.6 (`0c59af68`).

This is a small Neon milestone. It is separate from M71–M73, which another system is building, so
touch only what these three items need.

> **Reviewer notes (override the plan):**
> - **Confirm every item in the current code first.** The references below were checked on
>   2026-12-04 and may have moved.
> - Smallest safe change. Keep every CourseCraft rule: never crash (no unwrap/expect/panic in
>   non-test code; input-derived numbers are hostile), one runtime (play-time behaviour only in
>   `coursecraft-logic`), layering (`cargo xtask layers`), wasm stays working (build the web player
>   at the end), every user-facing string through `tl!`.
> - A runtime behaviour change updates `docs/spec/triggers.md` in the same step.
> - Add a `CHANGELOG.md` line under "Unreleased" for each fix, in plain words, committed by hand
>   (the driver's `git add` leaves CHANGELOG.md out). Mention the issue number, e.g. "(issue #26)".
> - Every step adds tests that fail without the fix. Dependencies: only what is already in
>   `Cargo.lock`.

## S1. Gradient eyedropper changes Colour 1 instead of the chosen colour (issue #26)

**Report:** make a solid fill, switch it to a linear or radial gradient, open Colour 2, use the
eyedropper and sample a colour: Colour 1 changes, Colour 2 does not.

**Cause (confirmed 2026-12-04):** `show_gradient_stops` (`crates/ui-egui/src/properties/shape_text.rs`
~3142) draws every stop with `show_color_field(ui, "", .., "prop_stop_color")`. The field's
eyedropper key is `crate::eyedropper::field_key(&id_salt)` (`crates/ui-egui/src/properties/mod.rs`
~1901, `eyedropper.rs` ~13), which is built only from the salt string and ignores the `ui.push_id`
around each row. So every stop has the same key, and the first stop drawn takes the pending pick.

**Fix:** give each colour field a unique eyedropper key, for example derived from the field's full
egui id (`ui.make_persistent_id(id_salt)`, which already includes the `push_id` scope) instead of
the bare salt, or a per-stop salt. Keep the key stable from frame to frame so a pick still lands.

**Check the whole editor for the same bug:** any other place where one `id_salt` is used for
several colour fields in a loop or list (state lists, table cells, theme colours, text highlight,
outline/fill pairs, player colours, and so on). Fix them the same way, and list them in the report.

**Tests:** two colour fields with the same salt in different `push_id` scopes get different
eyedropper keys; a pending pick for stop 2 is applied to stop 2 only (stop 1 unchanged). Also check
that the ribbon Font Color eyedropper still works.

## S2. The seek bar does not start at 0 on the next slide

**Report (owner):** play a slide, and while it is playing go to the next slide. On the new slide the
seek bar shows the position where the previous slide was left, instead of starting at 0:00.

**Where to look:** `crates/render/src/player_frame.rs` (`seek_drag`, `seek_drag_slide` ~190 and
~632), `crates/render/src/chrome.rs` (`seek_info`, `at_slide_end`), and `Player::seek_info` /
the base clock reset on slide entry in `crates/logic` (`enter_slide_inner`, `run/navigation.rs`).
Reproduce it first, in the desktop player, the editor Preview and the web (wasm) player, with
"Next" from the control strip, a Next button trigger, the menu and the keyboard. Find out whether
the wrong value is in the runtime (the new slide's clock really starts late, which would be a much
bigger bug) or only in the drawn bar (a held drag value, a cached position, smoothing or animation).

**Expected:** entering a slide that has not been visited, or one set to reset on revisit, always
shows the bar at 0 and the new slide's duration. A slide set to resume its saved state on revisit
keeps resuming where it was left (unchanged).

**Tests:** play slide 1 to the middle, go to slide 2 while playing: `seek_info().elapsed_ms` is 0
(or one tick) and the bar value drawn is 0. Same with the player paused. Revisit behaviour
unchanged. If the cause is in the runtime, update `docs/spec/triggers.md`.

## S3. Imported Storyline audio stops part way, then plays through on the second try (issue #25)

**Report:** in a course imported from Storyline (`.story`), clicking the slide's audio button starts
the audio, which then stops suddenly. Clicking again plays it from the start all the way through.
There is no sample file, so this step is an investigation that fixes only a cause it can prove.

**Hypotheses to check, in this order:**
1. **The audio object's timeline span is shorter than the audio.** When the object's span (or the
   slide timeline) ends, the runtime hides or stops the object's media. On the second click the
   slide timeline has already ended, so nothing cuts it off. Check how `coursecraft-story`
   (`crates/story/src/import`) sets the timing (`start_ms`, duration) of imported audio objects and
   of the slide, and what `coursecraft-logic` does to playing media when an object's span or the
   slide timeline ends.
2. **A play started by a trigger is cut by an autoplay cue, or a hidden-state or `start_state` rule**
   (see M68 and the PR #22 "hidden media stay silent" rules) when the object's timeline cue arrives
   after the click.
3. **The media driver** (`crates/render/src/media_driver.rs`, pending seeks, live plays) drops or
   restarts a play when the object's timeline starts or ends.

Build small test courses (by hand or through the CLI) that match each hypothesis: an audio object
with a span shorter than its clip, played by a button trigger before and after the slide end.

**What to change:**
- If the importer sets a span shorter than the real media length, or a wrong slide length, fix the
  importer (use the media's real duration when it is known), with a test in `crates/story/tests`.
- If the cause is a runtime rule, **do not change runtime semantics in this step.** Write the cause,
  the rule and a proposed fix in the report for the owner to decide.
- If no hypothesis reproduces the symptom, change nothing and say so in the report. Then list what
  the owner should ask the reporter for (a small sample `.story`, the CourseCraft version).

## Report

`docs/testing/m74-report.md`: for each step, the cause found, the fix (or why none), the tests
added, and for S1 the full list of colour fields that had the shared-key bug. For S3, a short
reply to issue #25 that the owner can post, in plain words, without promising a fix that was not
made.
