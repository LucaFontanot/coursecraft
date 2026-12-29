# Translations Window Implementation Plan (delivery 1 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One Translations window on the Slides tab, where each language says what is translated in it, and a globe at the bottom right to change the language shown.

**Architecture:** A language keeps a set of parts that are switched off (`CourseLanguage.off`, empty by default). `course_in_language` leaves a part that is off in the main language and notes which language the slides and captions are in (`Course.shown`), so the runtime and the readers know. Every list of texts and files filters by part in `coursecraft-format`, so the window, the counts, export and AI agree. The window is the current Languages window rebuilt with side categories.

**Tech Stack:** Rust, egui, craft-ui, craft-i18n.

**Spec:** `docs/superpowers/specs/2026-12-27-translations-captions-player-design.md` (Part 1). Captions window and player per language are deliveries 2 and 3, with plans of their own.

## Global Constraints

- No `unwrap`/`expect`/`panic!` outside tests; `unsafe_code = "forbid"`; L0–L5 build for wasm.
- Editing behaviour only through engine commands; each change is one undo step.
- `docs/spec/course-model.md` and `docs/spec/triggers.md` change in the commit that changes the behaviour; `docs/ui/ribbon.md`, `docs/ui/shell-panels-dialogs.md` and `docs/ui/feature-parity.md` (with its counts) in the commit that changes the UI.
- Every user-facing string goes through `tl!`. English source text.
- A course that does not use the new fields is written byte for byte as before and plays as before.
- A part that is off is not work to do: not in percentages, counts, canvas marks, warnings, export or AI. Switching it off deletes nothing.
- Never name the project, course, client, file or slide a rule came from.
- At most 4 cores at low priority; at most 2 agents at once; focused tests only. `cargo xtask ci` runs once, after the last task.

## Review Focus

1. A language with only Captions on must not make a one-language course show a globe to learners or a language choice in Publish (Task 2).
2. Progress saved in a language whose parts were changed later must open, in the main language if it is no longer offered (Task 2).
3. Right-to-left player over left-to-right slides, and the reverse (Task 4).
4. Typed text not stored yet when the author switches category, language or part must not be lost (Task 6).
5. A narrow window (1366×768) and a narrow status bar keep the globe and the window usable (Tasks 6, 7).

---

### Task 1: Parts of a language in the model and commands

**Files:**
- Modify: `crates/course/src/model/languages.rs`, `crates/course/src/lib.rs` (exports), `crates/course/src/validate/languages.rs`
- Modify: `crates/engine/src/commands/language.rs`, the command list entry for `language.add`/`language.update`
- Modify: `docs/spec/course-model.md` (Several languages)
- Test: `crates/course/src/model/languages.rs` tests, `crates/engine/src/language_command_tests.rs`

**Interfaces:**
- Produces:
```rust
#[serde(rename_all = "snake_case")]
pub enum LanguagePart { Slides, Media, Player, Captions } // Copy, Ord, serde
impl LanguagePart { pub const ALL: [LanguagePart; 4]; pub fn id(self) -> &'static str; }
/// The part a text id or media slot belongs to.
pub fn language_part(id: &str) -> LanguagePart;
pub struct CourseLanguage { /* … */ pub off: BTreeSet<LanguagePart> } // skipped when empty
impl CourseLanguage {
    pub fn translates(&self, part: LanguagePart) -> bool;
    /// Any part but Captions is on: learners can pick it for the course.
    pub fn is_offered(&self) -> bool;
}
```
- Commands: `language.add {language, name?, parts?}` and `language.update {…, parts?}`; `parts` is the list of parts that are on, unset means all (add) or unchanged (update). `language.report` gives `parts` for each language.

`language_part`: `course/…`, `scene/…`, `slide/<id>/title`, `master/<id>/title`, `chrome/…`, `menu/…`, `player_button/…`, `glossary/…`, `resource/…` (its file too) → Player; `slide/<id>/notes`, `master/<id>/notes`, slots ending in `/captions` → Captions; every other media slot (`image`, `audio`, `video`, `poster`, `fill`, `picture`) → Media; everything else, alternative texts (`…/alt`) included → Slides.

- [ ] **Step 1: Failing tests**
```rust
#[test]
fn every_text_and_file_belongs_to_one_part() {
    for (id, part) in [
        ("course/title", LanguagePart::Player), ("scene/a/title", LanguagePart::Player),
        ("slide/s/title", LanguagePart::Player), ("chrome/next", LanguagePart::Player),
        ("menu/m/title", LanguagePart::Player), ("player_button/b/label", LanguagePart::Player),
        ("glossary/g/term", LanguagePart::Player), ("resource/r/file", LanguagePart::Player),
        ("slide/s/notes", LanguagePart::Captions), ("slide/s/object/o/captions", LanguagePart::Captions),
        ("slide/s/object/o/video", LanguagePart::Media), ("slide/s/object/o/poster", LanguagePart::Media),
        ("slide/s/question/choice/c/picture", LanguagePart::Media),
        ("slide/s/question/choice/c/picture/alt", LanguagePart::Slides),
        ("slide/s/object/o/text", LanguagePart::Slides), ("slide/s/object/o/alt", LanguagePart::Slides),
        ("slide/s/question/prompt", LanguagePart::Slides),
    ] { assert_eq!(language_part(id), part, "{id}"); }
}
#[test]
fn a_language_with_every_part_on_is_written_as_before() {
    let json = serde_json::to_string(&CourseLanguage::new("fr")).unwrap();
    assert_eq!(json, r#"{"tag":"fr"}"#);
}
```
Engine: `parts_are_set_updated_reported_and_undone` — add `{"language":"fr","parts":["player","captions"]}`, assert `off == {Slides, Media}` and the report's `parts`; update to all four, assert `off` empty; undo restores; `"parts": []` and an unknown part are refused with nothing changed; texts stored before an update that switches Slides off are still in `texts`.
- [ ] **Step 2:** `cargo test -p coursecraft-course languages && cargo test -p coursecraft-engine language_command` → fails to compile.
- [ ] **Step 3:** Implement, with the spec section. A language with all four parts off is a validation error ("translates nothing").
- [ ] **Step 4:** Same commands → pass.
- [ ] **Step 5:** Commit "Languages: each one says what is translated in it".

### Task 2: What the parts change when a course is shown

**Files:**
- Modify: `crates/course/src/model/languages.rs`, `crates/course/src/model/types.rs` (`Course.shown`), `crates/course/src/caption_tracks.rs`
- Modify: `crates/format/src/languages.rs`, `crates/logic/src/suspend/v2.rs:479`, `crates/logic/src/run/language.rs`
- Modify: `apps/coursecraft-player/src/languages.rs:30`, `crates/publish/src/languages.rs`, `crates/publish/src/lib.rs:3182,3810,3842`, `crates/format/src/xliff.rs:700`, `apps/coursecraft-cli/src/languages.rs`, `apps/coursecraft-cli/src/lib.rs:2137`
- Modify: `docs/spec/triggers.md` (Several languages), `docs/spec/course-model.md`
- Test: beside each module

**Interfaces:**
- Consumes: Task 1.
- Produces:
```rust
/// Written by resolution only; refused in an authored course with `languages`.
pub struct ShownLanguage { pub tag: String, pub slides: String, pub captions: String }
pub shown: Option<ShownLanguage>, // on Course, skipped when None
impl Course {
    pub fn several_languages(&self) -> bool;     // any language that is_offered()
    pub fn picked_language(&self) -> &str;       // shown.tag, else main_language()
    pub fn slides_language(&self) -> Option<&str>;   // shown.slides, else language
    pub fn captions_language(&self) -> Option<&str>; // shown.captions, else language
}
```
- `language_choices()` and `best_language()` list only offered languages. `course_language(tag)` still finds every one.

Rules in `course_in_language`: units and files whose part is off keep the main language's. `language` is the tag when Player is on, else the main one (labels, `Player.RightToLeft`); `shown` is set only when a part that decides a language is off, so a language with all parts on resolves to exactly today's course. The slide title and its title box stay independent here. A captions-only language: its `media` captions become `caption_tracks` of the clip (its name, its tag) in the published course, in every resolved course and in Preview, unless the clip already has a track in that tag. Captions off: that tag's `caption_tracks` are left out. Captions made for a recording of the language's own, while Media is off, are left out too. Put this in one function, `pub fn apply_caption_parts(course: &mut Course)`, called by `course_in_language` and `keep_shown_only`, and by the editor's `shown_course` for the main language.

- [ ] **Step 1: Failing tests** in `crates/format/src/languages.rs`:
  - `a_part_that_is_off_shows_the_main_language`: French with title, text, picture and captions translated; `off = {Slides, Media}`: text and picture are the main ones, slide title and captions French, `language == "fr"`, `slides_language() == Some("en")`.
  - `player_off_keeps_the_main_labels`: `off = {Player}`: `language == "en"`, `picked_language() == "fr"`, slide text French.
  - `all_parts_on_resolves_as_before`: `shown.is_none()`.
  - `a_captions_only_language_is_a_caption_track_and_not_a_choice`: `language_choices().len() == 1`, `!several_languages()`, the clip has a track in `fr`.
  - `captions_off_takes_the_track_away` and `captions_of_an_own_recording_go_with_it`.
  In `crates/publish`: `a_captions_only_language_has_no_package_and_is_in_every_other`. In `crates/logic`: `progress_in_a_language_no_longer_offered_opens_in_the_main_one`, and `the_picked_language_is_saved_when_the_player_is_in_the_main_one` (`st.language == Some("fr")` with Player off).
- [ ] **Step 2:** Run the named tests in `coursecraft-format`, `coursecraft-publish`, `coursecraft-logic` → fail.
- [ ] **Step 3:** Implement with the specs. Every place that reads `languages.is_empty()` to mean "learners can choose" uses `several_languages()`; places that mean "there are translations to keep in step" (engine, clipboard, `keep_valid`) stay.
- [ ] **Step 4:** Named tests and the existing `languages` tests of the four crates and both apps → pass.
- [ ] **Step 5:** Commit "Languages: a part that is not translated stays in the main language".

### Task 3: Lists, counts, export and AI leave out what is off

**Files:**
- Modify: `crates/format/src/languages.rs` (`units_for`, `language_media`, `language_status`), `crates/ui-egui/src/translate_ai.rs:265`, `docs/spec/course-model.md`
- Test: `crates/format/src/languages.rs`, `crates/engine/src/language_command_tests.rs`

**Interfaces:**
- Produces: `language_texts`, `language_media` and `language_status` cover only parts that are on. `LanguageStatus` gains `pub parts: BTreeMap<LanguagePart, PartStatus>` with `pub struct PartStatus { pub total: usize, pub done: usize }`; Media and Captions files count as total only where the language has or needs one: `total == done == files set`.
- `unused` still looks at every stored text, so nothing of a part that is off is ever reported unused.

- [ ] **Step 1: Failing tests:** `a_part_that_is_off_is_not_work_to_do` (Slides off: no `slide/…/object/…` id in `language_texts`, `missing` counts only the others, and `unused` is empty with a stored slide text); `an_export_leaves_out_what_is_off` (the XLIFF for `fr` has no unit of Slides); `an_import_for_a_part_that_is_off_is_kept` (stored, not shown).
- [ ] **Step 2:** Run → fail. **Step 3:** Implement. **Step 4:** Run → pass.
- [ ] **Step 5:** Commit "Languages: what is not translated is not work to do".

### Task 4: Slides and player in different languages, in the players

**Files:**
- Modify: `crates/logic/src/builtins.rs:333`, `crates/logic/src/run/questions.rs:524`, `crates/logic/src/run/language.rs:124,140,327`, `crates/render/src/access/chart.rs:79`, `crates/render/src/results_page.rs:80`, `crates/render/src/{snapshot,offscreen}.rs` and `crates/render/src/compose.rs` (`set_text_language`, dates), `apps/coursecraft-player/src/a11y.rs`, `apps/coursecraft-player/src/print.rs:134`, `crates/course/src/caption_tracks.rs` (name of the first captions)
- Modify: `docs/spec/triggers.md`
- Test: `crates/logic/src/run/language.rs`, `crates/render/src/access.rs` tests, `apps/coursecraft-player` tests

**Interfaces:**
- Consumes: `picked_language`, `slides_language`, `captions_language`.
- Produces: `AccessNode.lang: Option<String>`, set on slide content when it differs from the player's; the web layer writes it as the `lang` attribute, `<html lang>` stays the player's.

Rules: `Player.Language` = picked language; `Player.RightToLeft` and the mirrored chrome = `course.language`; decimal comma, accepted answers, chart and text layout, dates on slides and the printed slide = slides' language; the first entry of **Caption language** = captions' language.

- [ ] **Step 1: Failing tests:** `typed_numbers_follow_the_language_of_the_slides` (player `it`, slides `en`: `2.5` right, `2,5` wrong; both `it`: `2,5` right); `player_language_is_the_picked_one_and_direction_the_players` (picked `ar`, Player off: language `ar`, right to left false; Player on, Slides off: true); `slide_nodes_name_their_language_when_it_is_not_the_players`; `the_first_captions_are_named_after_their_language`.
- [ ] **Step 2:** Run → fail. **Step 3:** Implement with the spec. **Step 4:** Run → pass, plus `cargo clippy --target wasm32-unknown-unknown -p coursecraft-player`.
- [ ] **Step 5:** Commit "Players: slides and player can be in different languages".

### Task 5: Ribbon group and one entry in File

**Files:**
- Modify: `crates/ui-egui/src/ribbon/spec.rs` (after `slides.slide_master` group), its dispatch, `crates/ui-egui/src/file_page.rs:718`, `crates/ui-egui/src/menu.rs`
- Modify: `docs/ui/ribbon.md`, `docs/ui/feature-parity.md`, `docs/roadmap.md` (Controls taken out of view)
- Test: `crates/ui-egui/src/ribbon/spec_tests.rs`, `crates/ui-egui/src/languages_tests.rs`

**Interfaces:**
- Produces: `UiAction::Translations` → `Editor::open_translations()` (replaces `open_languages`); group `slides.languages`, label "Languages and Captions", item `slides.translations`, "Translations", Large, globe icon. `slides.captions` is `NotYet` and hidden until delivery 2, listed in the roadmap.
- File page and menu: one entry **Translations…** in place of Languages…, Export Translation…, Import Translation… and Translate with AI…. Command search keeps finding "languages", "export translation", "translate".

- [ ] **Step 1: Failing tests:** `the_slides_tab_opens_translations`; `file_has_one_translations_entry`; `command_search_finds_translations_by_its_old_names`.
- [ ] **Step 2–4:** Run → fail, implement, run → pass (`ribbon`, `languages`, `file_page` tests).
- [ ] **Step 5:** Commit "Slides tab: Translations; File has one entry for it".

### Task 6: The Translations window

**Files:**
- Create: `crates/ui-egui/src/languages/window.rs`; move `crates/ui-egui/src/languages.rs` to `crates/ui-egui/src/languages/mod.rs` (state, commands, canvas, status bar)
- Modify: `crates/ui-egui/src/translate_ai.rs` (open for a given language), `docs/ui/shell-panels-dialogs.md`, `docs/ui/feature-parity.md`
- Test: `crates/ui-egui/src/languages_tests.rs`

**Interfaces:**
- Consumes: `DialogUi::categories`, `Category::new(key, icon, label)`, Task 1 commands, Task 3 status.
- Produces: `pub enum TranslationsCategory { Languages, Texts, Media, Files }` in `LanguagesUi.category`; `Editor::open_translations_at(category, tag: Option<&str>)`.

Width `DIALOG_LARGE`, title "Translations", one footer button Close.
- **Languages:** main language first, then a row each: name, "88%" (done of total over the parts that are on), what is translated in words ("Player, captions"), **Show**, **Edit…** (name learners see and the four check boxes), **Remove…** (asks again). **Add language…** shows the language list, the tag field, "What do you want to translate?" with the four check boxes all on, and, when Slide texts is off, "The slides stay in {language}." Add is disabled with its reason while no box is on. Languages that exist only as caption tracks are listed as "Captions" with Edit…; nothing is written until the author changes one.
- **Texts (n):** language choice on top, **To translate** / **All**, the rows as today, **Translate with AI…**. n counts what is to translate.
- **Pictures and media:** language choice, the rows as today, caption files included until delivery 2.
- **Import and export:** language choice, **Export…** and **Import…** with a line each on what they do; disabled with the reason on the web.
- With no further language, Texts, Media and Files show one line and **Add language…**.
- A category whose part is off says so, with **Translate it** that switches it on.

- [ ] **Step 1: Failing tests:** `adding_a_language_for_player_and_captions_only` (no "to translate" row of a slide text, `off == {Slides, Media}`); `the_count_beside_texts_leaves_out_what_is_off`; `a_typed_text_is_stored_when_category_language_or_part_changes`; `a_language_known_only_from_caption_tracks_is_listed_and_nothing_is_written`; `a_part_that_is_off_offers_to_switch_it_on`; `the_window_fits_1366_by_768`; keep the four existing tests, adapted to the new window.
- [ ] **Step 2–4:** Run → fail, implement, run → pass.
- [ ] **Step 5:** Commit "Translations window: languages, texts, media and files in one place".

### Task 7: The globe in the status bar, and the canvas

**Files:**
- Modify: `crates/ui-egui/src/languages/mod.rs` (`show_status`, `mark_untranslated`, `translate_in_place`, `publish_row`), `crates/ui-egui/src/status.rs:1325`, `docs/ui/shell-panels-dialogs.md`
- Test: `crates/ui-egui/src/languages_tests.rs`, `crates/ui-egui/src/u15_status_welcome_tests.rs`

**Interfaces:**
- Consumes: `several_languages()`, `CourseLanguage::translates`.

Globe and name with ▾ at the right end of the status bar, before the zoom; under 140 px of room only the globe, never nothing. Drawn when `several_languages()`. The menu lists offered languages, then **Translations…**. Accessible name "Language shown: {language}". On the canvas a language with Slides off shows the main texts without untranslated marks, and a double-click edits the main text. `title_too` translates a slide's title with its title box only while Slides and Player are both on.

- [ ] **Step 1: Failing tests:** `the_globe_is_at_the_right_end_and_changes_the_canvas`; `a_narrow_status_bar_keeps_the_globe`; `captions_only_draws_no_globe`; `with_slide_texts_off_a_double_click_edits_the_main_text`; `a_title_box_leaves_the_slide_title_alone_while_the_player_is_off`.
- [ ] **Step 2–4:** Run → fail, implement, run → pass.
- [ ] **Step 5:** Commit "Status bar: a globe for the language shown".

### Task 8: Texts of the interface, changelog, whole check

- [ ] **Step 1:** `cargo xtask i18n-texts`, translate the new texts in the 26 languages with the flow in `.superpowers/sdd/i18n/`, remove the outdated rows; `i18n`, `rtl`, `m111` tests pass.
- [ ] **Step 2:** CHANGELOG "Unreleased" and `docs/roadmap.md`: the milestone for the three deliveries, this one ✅.
- [ ] **Step 3:** By hand in a published course and in the editor: a language for player and captions only; pictures of the four categories and of the globe, light and dark.
- [ ] **Step 4:** Whole-branch review, fixes, then `cargo xtask ci` once.
- [ ] **Step 5:** Commit "Translations: interface texts and changelog".
