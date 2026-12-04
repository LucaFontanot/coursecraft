# M69 owner feedback (2026-12-03): fixes and font size units

Status: approved by the owner on 2026-12-03 (short designs agreed in conversation; bullets and
numbering are a separate design, `2026-12-03-bullets-and-numbering-design.md`).

## Why

The owner tested courses imported from Storyline and hit seven problems: a jingle that replays,
shadows whose blur looks like a spread, font sizes that do not match Storyline's numbers, motion
path points that cannot be typed, bullets drawn too high, shortcuts lost when the timeline is in
its own window, and a playhead that ignores clicks during playback.

## Goals and the agreed fix for each

1. **Jingle replays on the next slides (web player).** Object ids are unique per slide only, and
   the `.story` importer restarts them on every slide. A sound that ends by itself is never sent
   `Stop`, so `WebBackend` keeps its `<audio>` element, and `WebBackend::play` reuses any track with
   the same object id without comparing `src`. Fix in `coursecraft-playback`: a track is reused only
   when its `src` matches and its element has not ended; otherwise it is replaced. Check the desktop
   backend's two reuse paths (still decoding, paused) for the same `src` rule.
2. **Shadow blur draws as a spread.** `effect_copies` grows and shrinks hard-edged copies at equal
   alpha. Fix in `coursecraft-render`: copies fade outward (weights falling off with distance) and
   reach about `blur` beyond the edge; text shadows honour blur too (copies spread over offsets).
   Keep the copy count bounded by `max_effect_layers` (Lite mode stays cheap). Update the shadow
   wording in `docs/spec/course-model.md`.
3. **Font size unit preference.** The model stores slide px (CSS px, 96 dpi); Storyline and
   PowerPoint use points and the importers convert ×4/3. The UI shows px labelled " pt". Add
   Preferences ▸ Interface "Text size unit": **Points** (default) or **Pixels**. Display-only: the
   model stays in px. Applies to font size (ribbon combo, its preset list, Grow/Shrink, inspector,
   multi-selection, timer) and letter spacing (inspector, Character Spacing presets). Line height and
   paragraph spacing stay in px. In Points the preset list is the familiar 8–96 pt. Persisted in
   `prefs.json`. Fix the model docs that say letter spacing is in points, and the stale
   `knowledge-roadmap.md` line.
4. **Motion path point X/Y fields snap back.** The fields edit a per-frame copy. Fix: buffer each
   coordinate like the Duration field (`grid_panel::committed_drag`).
5. **Bullet not centred on the text.** `paint_marker` centres vector bullets from the marker galley
   top. Fix: centre from the baseline at half the x-height; text shadow and glow copies follow the
   same marker drawing. Add a y-position test.
6. **Shortcuts lost when the timeline is in its own window.** Forwarded keys are replayed after
   Space was handled, and "timeline focused" is tested against the wrong window's coordinates. Fix:
   replay forwarded events at the very start of the frame; the timeline body marks itself focused
   from its own input; Space and C work whenever the timeline is visible (docked or floating).
7. **Clicking the ruler during playback is ignored.** `tick` takes the playhead from the media clock
   before the seek is flushed to the backend. Fix: while a seek is pending (until the media clock has
   caught up), `tick` follows the seek anchor, and pending seeks are flushed before `tick`.

## Non-goals

- Bullets and numbering customization (own design).
- Ruler units for position and size (the Grid and Guides "Units" row stays disabled).
- Changing stored units in `course.json`.

## Approaches

Each item had one sensible fix (above); alternatives considered and dropped: keying web tracks by
slide (wider change, same effect), a real Gaussian blur pass (needs offscreen render targets the
renderer does not have), storing points in the model (breaks every saved course).

## Rules

`cargo xtask ci` green per step; runtime/player changes noted in `docs/spec/triggers.md` where they
touch runtime semantics (item 1 is player host behaviour: note it in the Media section); UI changes
update `docs/ui/` tables; every user-facing string through `tl!`; `CHANGELOG.md` Unreleased lines.
