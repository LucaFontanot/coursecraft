# Translations, captions and player per language: design

**Date:** 2026-12-27. **Status:** approved on 2026-12-27.

## Why

The features for multiple languages and for captions already exist, but they are hard to find.
Languages live under File › Translation. Captions are scattered across the contextual Audio/Video
tab, Properties › More…, the AI tab, the timeline menu and the Languages window. A slide without
audio cannot have captions. There is only one player for all languages. The author should be able
to manage everything from obvious places, without knowing how the course stores the data.

## Goals

1. One place for translations and one place for captions, both on the **Slides** tab.
2. Switch the language shown by the editor with a globe at the bottom right.
3. Captions of an audio clip, a video clip or the whole slide, managed the same way.
4. A different player per language, setting only the differences.
5. Translate only what is needed. Anyone who only wants captions and the player in another
   language must not see slides shown as unfinished work.

**Non-goals:** captions tied to a layer's timeline (audio and video clips on layers already have
them); a different slide layout per language; different course rules per language; automatic
translation without an AI provider configured by the author.

**It would be a failure if** two places remained that edit the same thing, if the author had to
choose "how to save" a caption, or if changing language changed the value of the course.

## Constraints

- Rules of `DESIGN.md`, "The Three Rules of a Busy Screen", and `docs/ui/`. Windows with `Dialog`.
- Every edit goes through an engine command and can be undone. One runtime (`coursecraft-logic`).
  Specs first: `triggers.md`, `course-model.md`. Strings with `tl!`.
- Existing courses open and play as before. A course that does not use the new fields stays
  byte-for-byte identical.

## Paths considered

| Choice | Alternatives | Decision |
|---|---|---|
| Where captions live | Bottom panel: always in view, but short. Large window: more room for many languages, but covers the slide | **Large window** (chosen by the owner). Shows a preview of the slide, so there is no need to see the one underneath |
| Player per language | Only the differences: other items follow the main language. Full copy: freer, but every change must be repeated | **Only the differences** (proposed, not overturned by the owner) |

## Part 1. Translations

**Ribbon.** Slides tab, new group **Languages and Captions**: two large buttons, **Translations**
(globe) and **Captions** (CC).

**Translations window.** Replaces the Languages window and gathers the entries from
File › Translation. Categories on the left, like the Player window. Opening from the File menu
shows a single item, **Translations…**.

```
Languages         │ Italian (main)
Texts (12)        │ English    88%   [Show] [Remove]
Images and media  │ Français   40%   [Show] [Remove]
Player            │
Import/Export     │ [+ Add language]
```

- **Languages:** list with the translated percentage, name seen by the learner, Show, Remove
  (asks for confirmation), Add.
- **Texts:** To translate / All filter. The number counts those to translate. "Still right" stays
  for a translation whose main text changed. **Translate with AI** lives here.
- **Images and media:** different files per language. The captions row is no longer here: a link
  opens the Captions window on the right clip.
- **Player:** says how many items differ for that language and opens the Player window on that
  language.
- **Import/Export:** XLIFF and CSV, as today.
- Above Texts, Images and Player there is the language chooser.

**What gets translated.** Each language has four checkboxes:

| Checkbox | Contains |
|---|---|
| **Slide texts** | everything read on the slide, questions and alternative texts included |
| **Images and media** | images, audio, video and video posters on the slides |
| **Player** | labels, titles of course, scenes and slides in the menu and bar, custom menu, custom buttons, resources with their files, glossary, and the differences from Part 3 |
| **Captions** | captions of clips and slides, and notes shown as a transcript |

A slide's title and its title box are translated together, as today, only when Slide texts and
Player are both switched on. Add language shows them all switched on and they can be changed
whenever desired.

```
Add language:     [English ▾]
What do you want to translate?
[ ] Slide texts   [ ] Images and media   [x] Player   [x] Captions
Slides stay in Italian.
```

- A part that is off is not "to translate": it does not enter the percentage, counts, slide
  markers or warnings. To the learner it shows the main language.
- Switching a part off deletes nothing: translations already done stay aside and return when it
  is switched back on.
- You can also start from the back. **+ Language** in the Captions window and picking a language
  in the Player window add the language with only that part switched on. No forced order.
- **Captions only:** the language is chosen in the captions menu and does not appear in the
  learner's globe, because nothing else would change. **Player, Slides or Images on:** appears in
  the globe.
- When slides stay in the main language, screen readers read their texts with the voice of that
  language, and the player texts with the voice of the chosen language.
- Written answers are graded in the language in which the slides are shown.
- The shown course therefore has two languages: the player's and the slides', almost always the
  same. `Player.Language` and `Player.RightToLeft` report the player's language, chosen by the
  learner. The bar and menu mirror according to the player's language, slide texts according to
  theirs.
- Languages that already exist have everything switched on and behave as before.
- A language that today exists only as a clip's captions appears in the window as a language with
  only Captions on. The course is not rewritten until the author edits it.
- Everywhere we ask "does the course have several languages?" (editor and learner globe, Publish
  choices), languages with only Captions do not count.
- Captions switched off: that language disappears from the captions menu as well.
- **Packages:** "one per language" skips languages with only Captions. Their captions go into all
  packages, as today.

**Globe.** `🌐 Italian ▾` at the far right of the status bar. Appears when the course has at least
two languages, counted as above. The list changes the language of the slide and preview; the last
item opens Translations. In narrow windows the globe alone stays, it never disappears.

## Part 2. Captions

**Captions window.** 1160×700 where the screen allows, resizable.

```
‹ Slide 3: Welcome ›    │ [slide preview with caption]
Whole slide        –    │ ▶ ───●──────────────  0:03 / 0:12
♪ intro.mp3        ✓    │ Start   End    Italian     English
▶ demo.mp4         ⚠    │ 0:00    0:02   Benvenuti   Welcome
                        │ 0:02    0:05   Iniziamo    [missing]
[Fill from ▾] [Import] [Export ▾] [+ Language]     [Cancel] [Save]
```

- **Sources** on the left: "Whole slide", then the audio and video clips of the slide and its
  layers. Marks: none, complete, something missing. The arrows at the top step from one slide to
  another.
- **Table:** one row per cue, one column per language. With many languages you choose which to
  show; the main one always stays. Add, split, merge, delete and sort rows; Start and End can
  also be taken from the current playback position.
- **Times written once** for all languages that use the same audio. A language with its own audio,
  or with an imported file that has different timings, has its own times: it edits on its own,
  with a warning and **Use main timings**, which matches row by row and asks for confirmation if
  the row count differs.
- **Fill from:** audio transcription (desktop only, as today), slide notes (split into sentences
  across the duration, only for "Whole slide"), AI translation of missing cells.
- **Import/Export:** WebVTT and SRT, in the chosen language.
- **Missing / to review:** an empty cell is marked; a translation whose main text changed later is
  marked and can be confirmed. To the learner a missing row shows nothing. Course validation warns.
- **+ Language:** even a language the course does not have yet. It is added with only the Captions
  part switched on (see "What gets translated").
- **Save** is a single undo step for everything changed in the window. Cancel, Esc and × ask
  before discarding changes.

**Other entry points** remain as shortcuts to the same window, already on the right clip:
contextual Audio/Video tab (one **Captions** button), Properties row (which languages exist and
**Edit…**), AI tab and timeline menu. The duplicate Import, Export, Delete commands and the
per-language rows in Properties › More… disappear.

**Where it is stored.** The author never sees it.
- Main language of a clip: `captions`, as today.
- Another language of a clip: `caption_tracks`. If the language has its own audio, or the captions
  are already among its files (`languages[].media`), they stay there, and the captions menu offers
  them anyway. Only exception: captions made for a language's own audio while Images and media is
  switched off. The timings would not match, so they are not offered and the window says so.
- Slide: two new fields, `Slide.captions` and `Slide.caption_tracks`, with the same shape as a
  clip's.

**In the player.**
- Slide captions follow the base timeline clock: they pause when paused and move with the seekbar.
  Look, CC button, C key and language choice are the same as for clips.
- While a clip with captions is playing or paused, only its captions are shown, even during
  silences: slide captions do not flash in between sentences. They return when the clip ends or
  stops. Never two at once. Video export follows the same rule.
- When a lightbox is open, slide captions are not shown.
- CC appears even when only the slide has captions. They stay off until the learner turns them on.
- A caption past the end of the slide is flagged by course validation.
- Video export writes them into the `.srt` or burns them into the picture, just like clip
  captions.

## Part 3. Player per language

At the top of the Player window you choose the language, or add one. For a language other than the
main one, every item shows the main value; when changed it has a mark and an arrow to return to
the main value. A change to the main language reaches every language that has not overridden it.
The preview shows the chosen language. **Apply** remains a single undo step for all touched
languages.

| Different per language | Same for all |
|---|---|
| Logo, cover, backdrop around the slide, background audio | Navigation, menu access, unlocking Next |
| Colours, light or dark theme, font, corner radius | Seekbar: what it allows |
| Layout; volume, speed, fullscreen, transcript, title visible or not | Completion, quizzes, scores, attempts |
| Custom buttons, custom menu, resources, glossary | Bar, Next and Previous, menu button: present or not; resume, keys, gestures |
| Labels, caption style | Player size and phone column layout |

Reason for the second column: the learner can switch language mid-course, and the course must
count the same (`triggers.md`, "Several languages"). For the same reason:

- In a language's custom menu, entries, order and texts can change. Whether a slide is locked is
  always decided by the main menu, and `Menu.TotalSlides` and `Menu.Progress` are counted on it.
- A language's custom buttons are free, actions included. If an action that completes the course,
  restarts it or changes a variable exists only in some languages, course validation warns.

- Cover and background audio currently live in Course Info › Cover and sound: they stay there,
  with the same language chooser.
- **Lists** (buttons, menu, resources, glossary): while the language follows the main one, their
  texts are translated as today. **Customise for this language** makes an already-translated,
  independent copy whose texts no longer appear among those to translate. Returning to the main
  one asks for confirmation and restores the previous translations.
- Per-slide settings ("Player on this slide") stay the same for all languages and win over the
  course's, as today.
- **Data:** the differences live in the language (`languages[]`) and are applied where the
  language becomes an ordinary course (`course_in_language`). All the player learns anew is the
  slide language separate from the player language.
- Applies to single-language packages too. Files used by a language enter the package only if that
  language is present.

## Order

Three deliveries, each usable on its own: Translations and globe, Captions, Player per language.

## How we know it works

- From an empty course: add a language, translate a title and see it on the slide without opening
  File.
- Add a language for captions and player only: no warnings on slides, and in the published course
  player and captions switch language while slides stay in the main one.
- Give captions in two languages to a slide without audio and to an audio clip, and see them in
  the published course, even after switching language.
- Change the logo for one language, then a colour in the main one: the language has its own logo
  and the new colour.
- A course with captions saved in both of today's ways opens, edits and plays the same.
- Keyboard, screen reader, 1366×768 window and right-to-left languages work.

## Left to the implementer

Command and field names; how to remember the main text of a translated row; how to split notes
into rows; table widget; warning wording; count and size limits.

## Choices made without asking

After a reviewer's check: what each checkbox contains; two separate languages for player and
slides; clip captions also cover its silences; locks and counts always from the main menu; free
buttons with a warning; bar, Next, Previous and menu present or absent for all languages; no
separate package for a captions-only language.

## Outside this document

The format version number: these new fields would also be refused by 0.21.0. That decision is
already open and covers the whole branch.

## Requests arrived during development (to be designed)

- **Translate everything from the slide.** With the globe on another language, the author edits
  texts and media directly on the slide and the change applies only to that language. Today this
  works for texts (double-click); images, audio, video and Properties panel fields still edit the
  main language.
- **Different layout per language.** Different object position and size, visibility and slide
  master per language. Previously outside this document; the user flags it as an advanced idea,
  not yet approved work.
