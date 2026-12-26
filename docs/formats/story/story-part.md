# The project part (`story/story.xml`)

Root element `story`, reached through the package's `main` relationship.

## Root attributes 🟡

| Attribute | Reading |
|---|---|
| `id` | project GUID (also used by the menu, `toc@projectId`) |
| `pG` | GUID of the scene shown first (the start scene) |
| `defRadStyle`, `defChkStyle` | default radio and checkbox styles |
| `renderingEngineType` | text renderer (`DirectWrite` seen) |
| `UseNewAutofitDefaults`, `UseNewFontScaling`, `autofitUpgraded`, `reviewItemLinkingUpgraded`, `defaultGenerateCC` | upgrade and behaviour flags; they change how text is measured, so an importer must read them before laying out text ❓. Half of the projects that carry the two autofit flags have them on, half off, and what they change is not known, so the importer reports `autoFit` instead of using it |

## Children, in saved order ✅

`varLst`, `mediaLst`, `sceneLst`, `toc`, `guideLst`, `propLst`, `defmgs`, `linkedReviewItemLst`,
`recLst`, `quizMgr`, `curCtx`.

## Variables (`varLst/var`) ✅

One `var` per variable, built-in or the author's own.

| Attribute | Reading | Status |
|---|---|---|
| `g`, `verG` | identity and version | ✅ |
| `name` | display name; built-ins are dotted (`Project.Progress`, `Slide.ElapsedTime`, `Player.…`, `Menu.…`, `Scene.…`, `Quiz<n>.ScorePoints`) | ✅ |
| `dataType` | `bool`, `num`, `text` | ✅ |
| `val` | initial value as text (`true`/`false`, a number, a string; empty for computed ones) | ✅ |
| `type` | `builtIn`, `user` (author variables: `num`, `bool` and `text` all seen) or `prop` (bound to an object property, e.g. a quiz's score) | ✅ |
| `propPath` | binding path into the published runtime (`_playerVars.<name>`, `_player.<shortId>.$<Prop>`) | 🟡 |
| `isRandom`, `randomMin`, `randomMax` | random initial number (needs the `RandomVariables` feature) → `random_start` | ✅ |
| `defaultEmptyIfZero` | number shown empty when zero → `empty_when_zero` | ✅ |
| child `localizedValue` | translation slot for text values | 🟡 |

Built-in GUIDs look fixed across projects (they are well-formed but hand-picked), so built-ins can
be recognised by GUID as well as name. 🟡 Mapping: user variables → `course.json` variables;
built-ins → CourseCraft built-ins where one exists, otherwise reported. `Project.*` → `Course.*`
(`ElapsedTime` → `TimeSpentMs`, `ActivityId` → `Course.Id`, `SceneNumber` → `Scene.Number`),
`Project.SlideTitle` / `SlideReference` → `Slide.Title` / `Slide.Reference`, `Scene.*` →
`Scene.*`, `Slide.ElapsedTime` → `Slide.TimeSpentMs`, `Slide.Id`, `Menu.*` → `Menu.*` (menu
sections are scenes: `MenuSection.*` → `Scene.*`, `Menu.SectionNumber` / `TotalSections` /
`SectionsViewed` → `Scene.Number` / `Course.TotalScenes` / `Course.ScenesViewed`),
`Question.Correct`, a quiz's `ScorePoints` / `ScorePercent` / `PassPercent` / `PassPoints`, and
`Player.LanguageCode` / `LanguageIsRightToLeft` → `Player.Language` / `Player.RightToLeft`.
Not mapped yet (learner-switched player settings): `Player.DisplayCaptions`,
`Player.AccessibleText`, `Player.ZoomToFit`, `Player.BackgroundAudioVolume`, and combined-results
`CombinedPassed` / `CombinedFailed` / `CombinedTotal`. Conditions compare by the CourseCraft
built-in's type, and "variable changes" triggers on mapped built-ins import.

## Scenes (`sceneLst/scene`) ✅

| Attribute / child | Reading |
|---|---|
| `g`, `verG`, `name`, `desc` | identity, name, description |
| `sceneType` | `scene` seen |
| `collapse` | editor UI state (collapsed in the map) |
| `primaryId` | ❓ (nil GUID seen) |
| `sldIdLst/sldId` | **ordered** slide relationship ids from `story.xml.rels` |
| `localizedName` | translation slot |

Scene order is the order of `scene` elements; slide order is the order of `sldId` inside each.

## Question banks (`quizMgr/bankLst/scene`) ✅

A question bank is stored as a `scene` element inside `quizMgr/bankLst`, with the same shape as a
normal scene plus `drawG` and a `bankProps` child (`rand`, `include`; `-1` reads as "all" 🟡). Each
question in a bank is an ordinary `sld` part listed in the bank's `sldIdLst`; bank questions are
not listed in any normal scene. ✅

The **draw slide** that pulls questions from a bank sits in a normal scene but its part has root
element `bankSld` instead of `sld` 🟡. It carries `bankG` (→ bank `scene@g`), `incCnt` (how many to
draw, `-1` = all), `rnd` (shuffle) and `sync` (❓), and a `questionLst` with one entry per bank
question (`sldG` → question slide `g`, `inc` = always include, `exc` = exclude, `link` ❓). In the
menu it appears as a `tocSlideDrawEntry`. Mapping: `course.json` question banks and random draw.

## Menu (`toc`) 🟡

A tree that mirrors scenes and slides for the player's menu: `tocSceneEntry` › `tocSlideEntry`
(and `tocSlideDrawEntry` for a draw from a bank, with `show`). Each entry has its own `g`, a `refG`
to the scene or slide it shows, a `corG` (❓), `expanded`, a nested `entryLst` (custom nesting) and
`localizedName` (renamed entries). `toc/deleted` holds entries removed from the menu. Mapping:
`course.json` player menu, with renames and hidden entries.

## Project settings (`propLst/prop`) 🟡

Settings are numbered properties, `prop id="<n>"`, whose content is either a typed child
(`bool@val`, `int@val`, `sz@w,h`) or text. Ids are opaque numbers; meaning must come from
differential samples.

| `id` | Reading | Status |
|---|---|---|
| 3 | **publish state**: an escaped XML document (text content) with the last publish target, per-target formats, Word export options, LMS settings (`lms@type` such as `Scorm2004`, `edition`, `reporting`; course and lesson ids; LRS settings with an *encoded password*), FTP target, and compression options | 🟡 |
| 4 | audio recording and encoding settings (escaped XML) | 🟡 |
| 15 | **slide size** (`sz@w,h`, in slide pixels) | ✅ |
| 18 | author display name (personal data) | 🟡 |
| 24 | project version string | 🟡 |
| others | booleans and ints with no known meaning yet | ❓ |

Publish settings map to `course.json` publish settings where they overlap (standard, reporting
status). Credentials and the encoded LRS password are **never** imported.

## Quiz manager (`quizMgr`) 🟡

| Element | Reading |
|---|---|
| `quizMgr` attributes | tracking (`trackMode`, `type` graded/survey, `lmsResultSlideG` = results slide used for LMS reporting, `slidesViewedNumber` + `slidesViewedUnit`, `totalSlidesSource`, `finishAction`, `finishUrl`, `showResult`, `numView`) |
| `defaults` | defaults for new questions: `points`, `attempts`, `shuffle`, `allowSkip`, graded and survey feedback |
| `bankLst` | question banks (above) |
| `quizLst/quiz` | one per results slide: `name`, `passScore` (percent), `timed`, `timeLimit` (ISO 8601 duration), `timerMode`, links to the four score variables (`passPoints`, `passPct`, `scorePoints`, `scorePct` → `var@g`), `resultSldG`, `resultMode`, review and retry flags, `mustPass`, `roundUpScorePercent`; children `questionIdLst`, `dataLst` |

Mapping: the results slide and pass mark in `course.json` questions and LMS reporting. Which
questions a quiz counts (`questionIdLst` empty = all? `resultMode`) is ❓.

## Other children

| Element | Reading | Status |
|---|---|---|
| `mediaLst/mediaLst` | the **media library**: one `media`, `audio` or `video` entry per asset, which objects reference by `assetG`. See `package.md`, "Media" | ✅ |
| `guideLst` | project guides (`vert`/`horz` › `guide@pos`, slide px from centre?) | 🟡 |
| `defmgs/item@key,value` | default master per role (`Content`, `Feedback`) → master `internalG` | 🟡 |
| `linkedReviewItemLst` | review/comment links | ❓ |
| `recLst@selRecId` | screen recordings | ❓ |
| `curCtx/curLst` | editor's current context (selection) | ❓ |
