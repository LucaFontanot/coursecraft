# Parity and roadmap leftovers: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** close the gaps left in `docs/roadmap.md` (hidden controls, M56–M65 leftovers, the SCORMCraft comparison), the simple ones first.

**Architecture:** three lanes with separate files run side by side, each in its own worktree: A runtime and model, B editor, C output and tools. The coordinator reviews each task and merges it into the branch `parity`. Nothing reaches `main` or a remote without the user's yes.

**Tech stack:** Rust workspace, egui, `craft-ui`, `craft-i18n`.

**Spec:** `docs/roadmap.md`; rules in `AGENTS.md`, `docs/spec/triggers.md`, `docs/ui/`.

## Global constraints

- All agents together use at most 4 cores at 80%, at the lowest priority. Every `cargo` or other heavy command goes through the `low` wrapper named in the dispatch.
- Focused tests only (`cargo test -p <crate> <filter>`). `cargo xtask ci` runs once, after the last task, by the coordinator.
- `AGENTS.md` golden rules: no panics outside tests; wasm works for L0–L5; edits are engine commands; play-time behaviour only in `coursecraft-logic`; rule 9 on sources.
- A runtime change updates `docs/spec/triggers.md`; a control updates `ribbon.md` or `contextual-tabs.md` and `feature-parity.md` with its counts; a new command gets its line in `docs/cli.md`.
- Interface text goes through `tl!`. An old project opens unchanged: new model fields are optional and omitted when unset.
- SCORMCraft is MIT: data or code reused from it is credited in `ATTRIBUTION.md`.

## Review focus

- A finished learner reopens a course: the result stays.
- A course language with a region or odd case (`pt_br`, `ZH-hans`), or none: the right labels, else English, never blank.
- Published labels in Japanese, Chinese or Korean: their glyphs are in the published fonts.
- A division or modulo by zero, a reversed clamp or a huge number in a trigger: no panic, no NaN.
- A damaged or hostile zip or translation file: a plain message, bounded work.

## Wave 1: small, independent

### A1: A finished SCORM course stays finished
**Files:** `crates/lms/src/bridge.rs`, `crates/lms/src/tests.rs`, `crates/lms/tests/strict_scorm12.rs`, `crates/lms/tests/strict_scorm2004.rs`, `docs/spec/triggers.md` (lines 913, 1202, 1224, 1225), `xtask/src/lms_conformance/`, `docs/testing/lms-conformance.md`

- [ ] Failing tests on both strict engines: pass a course, `finish_session`, `relaunch()`, `start` with a new bridge. SCORM 2004 must still read `completed` / `passed`, SCORM 1.2 `passed`, and the start plan must resume. Same after `checkpoint` only. Today they read `incomplete` / `unknown` and `incomplete`.
- [ ] `checkpoint` and `finish_session` always write `suspend`. Remove `exit_finished`.
- [ ] Add a conformance scenario that reopens a finished course. Do not run Docker: list it as not run.
- [ ] Update the spec with the reason: any other value ends the attempt and the next launch starts a new one. Commit.

### A2: Player labels in the course's language
**Files:** create `crates/course/src/player_labels.rs` and `crates/course/data/player-labels/<code>.tsv`; modify `crates/course/src/lib.rs` (`chrome_string`), callers of `chrome_string_default` that show a label, `ATTRIBUTION.md`, `docs/ui/localization.md`, `docs/spec/course-model.md`

**Produces:** `pub fn player_label(language: Option<&str>, key: &str) -> Option<&'static str>`; order: course override, exact tag, script or base language, English.
- [ ] Languages: de, es, fr, id, it, ja, ko, nl, pl, pt-BR, th, tr, vi, zh-Hans. Every key of `CHROME_STRINGS` in each.
- [ ] Tests: every catalog has exactly the keys of `CHROME_STRINGS` and the same placeholders; `it-IT`, `pt_br` and `ZH-hans` resolve; `xx` and none give English; an override wins; XLIFF export takes the shown default.
- [ ] Test in `crates/publish`: a Japanese course's published fonts cover its label glyphs. Commit.

### A3: Conditions, variable operations and number formats (M57)
**Files:** `crates/course/src/model/triggers.rs`, `crates/course/src/validate/`, `crates/logic/src/`, `crates/ui-egui/src/triggers.rs`, `docs/spec/triggers.md`

**Produces:** `CmpOp::{StartsWith, EndsWith, IsEmpty}` with ignore-case forms where text compares have them (`Not` covers the negatives); `VarOp::{Append, Modulo, Min, Max, Round, Absolute}`; random between two variables; `%name:0.00%`, `%name:,%`, `%name:000%`, `%name:mm:ss%`.
- [ ] A `Player::handle` test per operation, and for modulo by zero (value unchanged, one warning, as division does today).
- [ ] An unknown format shows the plain value. Editor sentences and pickers for each. Spec. Commit.

### A4: Completion rules and the video guard
**Files:** `crates/course/src/model/types.rs` (`TrackingSettings`, `NextRequirement`), `crates/logic/src/`, Publish › LMS, `next_rule_editor`, `docs/spec/triggers.md`

**Produces:** `TrackingSettings.rule: Any | All` (default `Any`, today's behaviour) and `TrackingSettings.variable`; `NextRequirement::MediaEnds`.
- [ ] Runtime tests: `All` waits for each enabled condition; a seek to the end does not count as watched; a slide without media is not held; resume keeps what was watched. Commit.

### B1: The hidden controls
**Files:** `crates/ui-egui/src/ribbon/spec.rs`, `ribbon/help.rs`, create `crates/ui-egui/src/about.rs`, `docs/roadmap.md` › Controls taken out of view, `docs/ui/`

- [ ] `help.about`: a window in the shared dialog frame with name, version, licence, credits link and Copy System Info.
- [ ] `audio.options`: opens Course Info at Cover and sound.
- [ ] `video_opt.play`, `audio_opt.play`: play and stop the selected clip in the editor, with trim and cuts, changing nothing in the course; stops on deselect, slide change and preview.
- [ ] Remove the four rows from the roadmap table; the test `hidden_controls_are_listed_in_the_roadmap` stays green. Commit.

### B2: All triggers of the course in one list
**Files:** create `crates/ui-egui/src/all_triggers.rs`; a button in the Triggers panel and a ribbon entry; engine batch command if none fits

- [ ] Search, filter by kind and by problem, open at the trigger; enable, disable and delete many as one undo step. Covers slides, layers, masters and banks. 2,000 triggers scroll without a full redraw. Commit.

### B3: Contrast fixer
**Files:** `crates/course/src/audit.rs`, create `crates/engine/src/commands/contrast.rs` and `crates/ui-egui/src/contrast_fix.rs`

**Produces:** `pub fn nearest_readable(color: Rgba, background: Rgba, minimum: f64) -> Rgba`; command `course.fix_contrast`.
- [ ] One row per colour pair with Keep, nearest shade, white, black or a picked colour; one undo step; offered after an import and from Check Course. An unknown background is never changed. Commit.

### C1: Package check and course contact sheet
**Files:** create `crates/control/src/package_check.rs`; `apps/coursecraft-cli/src/`, `apps/coursecraft-mcp/src/tools.rs`, `docs/cli.md`

**Produces:** CLI `check-package <zip> [--json]` and MCP `package_check`; MCP `contact_sheet`; `render_preview` gains `device: "desktop" | "phone"`.
- [ ] Built on `coursecraft_strict_lms::manifest::validate_package`: standard found by itself, launch page there, every listed file there, safe paths, bounded entry count and unpacked size.
- [ ] Tests: each standard CourseCraft publishes passes; a missing file, a `../` path, a wrong launch page and a non-zip each give their own finding. Commit.

### C2: Fuller review document
**Files:** `crates/export/src/pages.rs`, `docx.rs`, `pdf.rs`, the export dialog, the CLI

- [ ] Options, off by default: triggers in plain words, question answers with feedback, alt text, narration text. Trigger sentences come from one shared function, not a copy of the editor's. Commit.

### C3: Captions with the MP4 export
**Files:** `crates/export/src/mp4.rs`, the export dialog, the CLI

- [ ] `captions: None | File | Burned`; File writes `.srt` beside the video. Times follow trims, cuts and the slide's place in the video. Commit.

### C4: XLIFF 2.0 and CSV translation files
**Files:** `crates/format/src/xliff.rs`, create `crates/format/src/xliff2.rs` and `translation_csv.rs`

- [ ] The same unit ids and import report as 1.2, the same limits; a CSV cell that starts with `=`, `+`, `-` or `@` is written safely and read back unchanged. Commit.

## Wave 2: medium (each gets its own task text before it starts)

| Lane | Work | Roadmap |
|---|---|---|
| A | Events: focus gained and lost, slide left, layer shown and hidden, media starts, pauses and reaches a time; actions: seek the timeline, stop all media, set focus, reset states | M57 |
| A | Quiz: time limit per quiz, always and never include in a draw, several results slides, points penalty | M61 |
| A | Resume: always, never or ask; learner's volume and speed remembered | M58 |
| B | Alt text per state; screenshot; stacked text; guides per slide; captions and player labels in Find | parity |
| B | Spell check with the dictionaries installed on the computer, and English (UK) | parity |
| B | Inner and several shadows, gradient outlines, layered slide backgrounds, backdrop blur | M60 |
| B | Import report window with links to the slide and object | M65 |
| C | `.story` import catch-up: what CourseCraft already has | M56 |
| C | Courses that work offline, and results sent when the connection is back | parity |
| C | Common Cartridge export | parity |
| C | LTI: pick a course from the LMS, class list | parity |

## Wave 3: large (a design each, one at a time)

1. Charts, with PowerPoint charts imported as charts.
2. Several languages in one course, with a learner's picker, media and captions per language (M63).
3. Components: reusable groups with overrides.
4. Rise 360 import.
5. Player and navigation revision: menu tree, layouts, custom buttons (M58).
6. Motion path handles, presets and loops (M59).
7. Phone-friendly flow layout.

## Waiting for a decision

- Signed updates: need a signing key kept by the project's owner.
- Hosted web editor and start page news: need a place to host them.
- Left out by the owner on 2026-12-09: AI pictures, sounds and music; camera zoom.
- Not planned: screen recording, 360° images, characters, stock libraries.

## The full run: one lane per area

On 2026-12-26 the user asked for the whole roadmap with many agents in parallel. This replaces the three-lane order above; tasks keep their text where they have one. Builds queue, three at a time, under the same CPU cap.

### Group 1: starts now (beside A1, B1, C1)

### D: Player labels
Task A2 above, all of it.

### E: Triggers and variables (M57)
Task A3 above, then the rest of `docs/roadmap.md` › M57, in this order: events focus gained and lost, slide left, layer shown and hidden, media starts, pauses and reaches a time, right click or long press, slider released; actions seek the timeline, stop all media, pause and resume the background audio, set focus, reset object states; variables with a random start value and empty text when zero; the "has been visited" condition. Each event and action works in the runtime, the trigger editor, validation and the spec.

### G: Questions and quizzes (M61)
`docs/roadmap.md` › M61, in this order: always include and never include in a bank draw; time limit per quiz; points penalty for a wrong answer; several results slides, each with its own questions and pass mark; review options (show the correct answers, only the wrong ones); quiz defaults per course; draws that keep groups together. Several questions on one slide is not part of this.

### I: Review document and captions in video
Tasks C2 and C3 above.

### J: Translation files and spelling
Task C4 above. Then spelling: use the Hunspell dictionaries installed on the computer (Linux system folders, a folder the user picks on every system) for the course's language, bundle English (UK), and mark nothing when no dictionary is found, saying so. Bundle only dictionaries under a permissive licence, with their notice.

### K: `.story` import catch-up (M56) and the import report (M65)
`docs/roadmap.md` › M56, everything CourseCraft already has a feature for and the importer still leaves out, where the catalog documents the field. Without a documented field or a sample, leave it reported: never guess a meaning. Then the inspector `cargo xtask story-inspect` of M65.

### M: Charts
Column, bar, line and pie objects with editable data (typed or pasted from a spreadsheet), theme colours that stay apart for colour-blind readers, a title, legend and value labels, a data table for screen readers, all exports and the web player. PowerPoint charts import as charts instead of `SkipKind::Chart`; stacked, 3-D and combined ones are simplified and reported.

### N: Common Cartridge and offline courses
A `.imscc` export: a module per scene, a page per slide with its text, pictures, media and transcript, a QTI quiz per scene. What the format cannot hold is reported. Then "Works offline" for web and LMS packages: a service worker that keeps the course's files, and LMS data lost while the connection was down is sent again when it is back.

### O: LTI: pick a course, class list, late grades
Deep Linking, Names and Role Provisioning (who has not started, who finished, the score), and grades that are kept and sent again when the LMS cannot be reached. In `crates/lti` as pure functions, the server in `apps/coursecraft-lti`.

### P: Rise 360 import
A SCORM package published from Rise becomes an editable course: text, lists, pictures, media, quizzes, tabs and accordions as layers, with the usual import report. SCORMCraft's reader (`crates/scorm/src/rise.rs`, MIT) may be reused with credit.

### Group 2: starts as lanes above are merged, because it edits the same files

- **B:** B2 all triggers in one list, B3 contrast fixer; then screenshot, stacked text, guides per slide, Find in captions and player labels, move objects between slide and layer.
- **F:** A4 completion rules and video guard; resume always, never or ask; volume and speed remembered (M58).
- **L:** visual effects (M60): inner and several shadows, gradient outlines, line caps, layered backgrounds, backdrop blur, blend modes; alt text per state.
- **Q:** several languages in one course (M63), after D and J.
- **R:** components.
- **S:** motion paths and timeline (M59).
- **T:** player and navigation revision (M58), after D and F.
- **U:** media in depth (M62), scrolling text boxes and text styles by level (M63), masters (M64), after K.
- **V:** phone-friendly flow layout, last.
- **W:** leftovers noted across the roadmap: spotlight follow-ups, web autosave, picture decoding off the interface thread, preview settings, undocked panels, quiz from a document.
