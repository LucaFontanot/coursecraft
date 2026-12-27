# M112 plan: completion rules and charts

Authors can combine completion rules with ALL or ANY, hold Next until slide videos have been
watched, and insert editable data charts that render identically across canvas, preview, published
courses and exports. Follows M111 (0.21.0).

## Where we are

- `course.tracking` supports `slides_viewed` (`all` or `at_least`) and `quiz`, always combined as
  ANY; there is no percent rule, no variable condition rule, and no ALL mode.
- `submit_results` always emits `Effect::Score` and `Effect::Completion` at once, and SCORM 1.2
  writes `adlcp:masteryscore` whenever `course.quiz` is set.
- `NextRequirement` supports `nothing`, `timeline_ends` and `variable`; there is no video guard,
  and hosts do not report `media_time` for plain videos or `media_failed` to `coursecraft-logic`.
- There is no `ObjectKind::Chart`; PowerPoint charts are skipped as `SkipKind::Chart`.

## Decisions

### Completion rules and video guard

- **`tracking.mode` (`any` default, omitted | `all`)** plus `slides_viewed: {mode:"percent", percent}`
  (`1..=100`, threshold `ceil(total * percent / 100)`) and `tracking.variable` (reusing `Condition`,
  disallowing slide-scoped `ObjectState`, `Timer.*`, `Random`, and empty `All`/`Any`). Default
  courses save byte-identical; `SCHEMA_VERSION` stays `1`.
- **Under ALL, no finished status reaches the LMS before every other rule is met.** When a quiz
  submits while other rules remain open, `Player::results` stores durable `held_quiz` and emits
  only `Effect::Score { raw, max, percent, status: Incomplete }` (no `Effect::Completion`). When
  the last remaining rule is met, the runtime emits `Effect::Score` and `Effect::Completion` with
  the held status (`Passed`, `Failed` or `Completed`; a fail reports `Failed`, never `Completed`;
  a later passing retry reports `Passed`).
- **Explicit `complete_course` triggers stay the author's override**; validation warns when paired
  with `mode: all`.
- **No LMS can finish the course early; only standard data elements are used.**
  - SCORM 1.2: omit `adlcp:masteryscore` under `all` when any non-quiz rule is active (and in
    `PretendLmsSession`). `Effect::Score(Incomplete)` writes `score.raw` and leaves `lesson_status`
    `"incomplete"` (`exit = "suspend"`).
  - SCORM 2004: no `masteryscore`/`sequencing` (also clear `scaled_passing_score` in
    `PretendLmsSession`). `Score(Incomplete)` writes score and keeps `completion_status="incomplete"`,
    leaving `success_status` untouched.
  - cmi5: add `MoveOn::CompletedAndPassed` when `all` combines quiz (with passing score) and
    another rule; `XapiBridge` ignores `Score(Incomplete)` and emits `passed`/`failed` + `completed`
    on release. xAPI (`tincan.xml`): same bridge rule.
  - LTI 1.3: `Score(Incomplete)` sends `InProgress`/`Pending` with `scoreGiven`; release sends
    `Completed`/`FullyGraded`.
- **Suspend and resume (`cc3:`).** `encode_suspend` keeps emitting byte-identical `cc2:` when
  neither held/reported ALL tracking nor watched videos are present, and emits `cc3:` (sections
  1–10 plus compact tracking flags/held quiz and per-slide video bitmasks with video layout keys)
  otherwise. `decode_suspend` loads `cc1:`, `cc2:` (from 0.21.0) and `cc3:`, fits comfortably
  inside SCORM 1.2's 4,096 chars, avoids duplicate reports on relaunch, and safely imports across
  republished builds. `LmsBridge` and `XapiBridge` mark `durable_changed` on `Effect::Score`.
- **Video guard (`NextRequirement::VideosWatched`).** Holds Next until every non-hidden
  `ObjectKind::Video` on the base slide and currently visible layers is watched or failed.
  Playthrough is tracked in `ClipMap` clip time (respecting trims, cuts and playback speed):
  seeking ahead (`VideoSeek`, `PlayerSeek`, or large jump) breaks the contiguous frontier and does
  not credit skipped video; rewinding to or before the frontier resumes credit; replay keeps the
  watched mark. New `Input::MediaFailed` unlocks a video that fails to load/decode without firing
  `media_ends` on the web; desktop/preview emit `MediaFailed` then `MediaEnded`. Web videos
  (YouTube/Vimeo) never hold Next and validation warns. Next shows `nextLockedVideosTooltip` and
  exposes `value = None` + `hint = tooltip` to screen readers (`aria-disabled="true"` already marks it unavailable).

### Charts

- **`ObjectKind::Chart`**: `column`, `column_stacked`, `bar`, `bar_stacked`, `line`, `pie`,
  `doughnut`. Categories (max 64) + series (max 12) of `Option<f64>` (`None` is a gap, never `0`).
  Title, legend position (`bottom|top|left|right|none`), axis titles, `show_values`,
  `number_format` (`auto|integer|decimal|percent`) with an optional prefix and suffix, optional `min`/`max`, `font`, `text_size`, `patterns`,
  `text_color`, `background`. All scaling runs in `f64` to handle equal, zero, negative, huge and
  tiny values; pie/doughnut ignores non-positive values and draws an empty state when total ≤ 0.
- **Theme & accessibility.** Series start from `Theme::effective_slot(Accent..Accent6)` as plain
  `Color` values so retheme and theme packs recolour them. Meaning never rests on colour alone
  (line markers, legend in drawing order, optional bar patterns, direct pie/doughnut labels, high-
  contrast ink on bars/slices). Screen readers get a semantic HTML `<table>` via `access.rs` with
  alt text (`object.description`) or a generated summary.
- **One renderer, one command set.** Drawn in `coursecraft-render` (`paint/charts_tables.rs`) so
  canvas, Preview, web/desktop players, thumbnails, PDF and MP4 match. Four engine commands
  (`chart.insert`, `chart.set_data`, `chart.set_options`, `chart.set_series_color`) drive Insert ›
  Chart, Chart Tools contextual tab, Properties › Chart, Chart Data Grid (with spreadsheet paste,
  add/delete/reorder, RTL), CLI and MCP.
- **PowerPoint import** reads cached values from `c:chart` (never embedded `.xlsx`); unsupported
  and combined charts report `SkipKind::Chart` by name.

### Around it

- No new crates; no Phosphor TTF regeneration (reuse existing `Icon` variants); our own look from
  `DESIGN.md`.
- Stay out of contributor work: `picture.screenshot`, `video_opt.play`, `audio_opt.play`,
  `audio.options`, `help.about`.

### Who does what

Gemini Helium (high) builds, one step at a time, one commit per step. Neon reviews and fixes after s2, s4, s6
and s8. DeepSeek runs the break-it hunt.

### Patent guardrails

From Neon's check of 2026-12-27 (research, not legal advice; nine patents were read only as summaries):

- Video guard: watched parts are tracked in the player only. No playlist or manifest rewriting, no attention tracking, no questions added to prove attention.
- Completion rules only decide a status. They never reorder or choose content, and use only elements the standards define.
- Charts: the chart always stays visible beside its data table (US10191979B2). No sound made from data, no built-in speech for data points (US9785336B2).
- No suggested or generated charts (US11093703B2). Chart values are never read out of a picture (US9805483B2, US10140512B2).
- The data grid holds plain labels and numbers: no formulas and no fill patterns across cells (US10789414B2).

## Not in this milestone

- Chart placeholders (`m41_placeholder_tests` asserts `"chart"` is rejected), animation by series,
  combined charts, 100% stacked / radar / scatter / 3D charts, suggested or generated charts, live
  or external data bindings.
- Re-sending cmi5 `passed` after a released `failed` in the same session (existing M25 cmi5 rule).

## Part A

| Step | What |
|---|---|
| s1 | Completion model (`TrackingMode`, `Percent`, `variable`), validation, refs/logic-guard/scope/pack, `course.set_tracking`, and `coursecraft-logic` ALL/ANY runtime + specs |
| s2 | Completion across all 5 LMS standards (SCORM 1.2/2004, cmi5 `CompletedAndPassed`, xAPI, LTI 1.3), `cc3:` suspend/resume, and `PretendLmsSession` open-rules status |
| s3 | Video guard (`NextRequirement::VideosWatched`): model, validation, `CHROME_STRINGS`, `Input::MediaFailed`, `ClipMap` playthrough tracking, `cc3:` watched marks, all 3 hosts, chrome/a11y + specs |
| s3b | Video guard in every host: web player, desktop, Preview, MP4 export; locked tooltip and screen-reader text |
| s4 | Editor UI for completion rules and video guard (`tracking_ui.rs`, Course Settings, Publish, Player Settings, Slide Properties, Preview LMS panel open-rules checklist) |
| s5 | `ObjectKind::Chart` model, validation, full non-UI `ObjectKind` checklist (`fonts_used`, `strings`, `xliff`, `retheme`, `contrast`, `audit`, `slide_size`, `delta`, `layout_copy`, `scope`, `export/pages`), 4 engine commands & undo tests |
| s6 | Shared chart painter (`compose.rs`, `paint/charts_tables.rs`, `paint/mod.rs`) and screen-reader `<table>` (`access.rs`): all 7 chart kinds, edge values, contrast, RTL, PDF/MP4/thumbnail parity |
| s7 | Chart editor UI: Insert › Chart, Chart Tools contextual tab, Properties › Chart (`table_chart.rs`), Chart Data Grid (type, spreadsheet paste, add/delete/reorder, RTL), canvas double-click, UI docs |
| s8 | PowerPoint `c:chart` cached-value import (`crates/pptx/`), reporting unsupported and combined charts by name as `SkipKind::Chart` |
| s9 | 26 interface translations (`locales/*/coursecraft.tsv`) for all new M112 `tl!` strings + i18n sweep |
| s10 | Docs (`cli.md`, specs, `roadmap.md`, `CHANGELOG.md`), CLI/MCP checks, `examples/completion-and-charts/` sample course, and Playwright published-course browser check |
| s11 | Break-it hunt |

## Part B

Every bug the hunt confirms is fixed with a regression test. Then a review with fixes, the full
gate (`cargo xtask ci`), and the Linux, Windows and browser checks on `release-check/<version>`
before anything is tagged.
