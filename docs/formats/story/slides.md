# Slides, layers and objects

Slide parts (`story/slides/*.xml`), masters (`story/slideMasters/*.xml`) and layouts
(`story/slideLayouts/*.xml`) share one vocabulary: a *surface* with a timeline, a background, a
shape list and triggers. Objects inside reuse most of the same children.

## Root elements ✅

| Root | Part | Notes |
|---|---|---|
| `sld` | slide | the usual case, including question slides |
| `bankSld` | slide that draws questions from a bank | see `story-part.md` |
| `master` | slide master | adds `fonts`, `clrLst`, `layoutIdLst`, optional `textStyles` |
| `layout` | slide layout | feedback layouts also carry layer-style flags (`modal`, `pause`, `presentAs`) |

## Surface attributes (slide, layer, state, master, layout) 🟡

`g`, `verG`, `id` (small integer index within its parent), `name`, `role` (empty for content; for
masters and layouts: `Content`, `Feedback`, `Correct`, `Incorrect`, `TryAgain`, `Review`, `Blank`,
`ThankYou`…), `layoutG` (→ layout), `layoutType` (`Content`, `Quiz Questions`, `Quiz Review`),
`showMasterSp` (draw master objects), `resetMode` (`auto` = resume state on revisit 🟡), `state`
(a bit field ❓), `clrScheme`, `backVis`, `hideToc`, `advMode` (`user` = advance by user, ❓ `auto`),
`linkType`, `showInReview`, `includeInSlideCounts`, `useNextTrans`, `zoomTransDur`.

Masters and layouts add `internalG` (a stable id used by `story.xml/defmgs` 🟡), `copyG`,
`copyVersionG` and `useCnt` (how many slides use it).

## Slide children, in saved order 🟡

`tmProps`, `tmCtxLst`, `sz`, `bg`, `shapeLst`, `sldLayerLst`, `trigLst`, `trans`, `note`,
`localizedNote`, `navData`, `panRect`, `panTime`, `propBag`, `thumb`, `szCalc`, `localizedName`.
Some are omitted when empty.

| Child | Reading | Status |
|---|---|---|
| `sz` | `0×0` on slides (inherit the project size from `story.xml` prop 15) | 🟡 |
| `bg` | background: line style + gradient/overlay fill (see "Fills") | 🟡 |
| `shapeLst` | the base layer's objects, **in z-order** (first = bottom) | 🟡 |
| `sldLayerLst` | layers on this slide (`sldLayer`, or `feedBackLayer` on question slides) | ✅ |
| `trigLst` | slide-level triggers | ✅ |
| `trans` | slide transition (empty = none) | 🟡 |
| `note`, `localizedNote` | slide notes, translation slot | 🟡 |
| `navData` | player buttons on this slide: `prev`, `next`, `submit`, `menu`, `res`(ources), `glos`(sary), `notes`, `seek`(bar), `replay`, `play`, `search`, swipe gestures | 🟡 |
| `panRect`, `panTime` | zoom region and its timing | ❓ |
| `propBag` | key/value bag (`prop` › `key`, `val` › typed child) | 🟡 |
| `thumb` | thumbnail size (`sz`) | 🟡 |
| `szCalc` | how the slide scales on size change | ❓ |

## Geometry ✅

Units are **slide pixels**, origin top-left. Objects store `loc@l,t,r,b` (absolute rectangle on the
slide), `sldSz@w,h` (the slide size they were placed on) and `bounds@l,t,r,b` (the drawn box relative
to `loc`, inset for text and outlines 🟡). `rot` is the rotation in degrees 🟡. Mapping to
`course.json`: `x = l`, `y = t`, `w = r − l`, `h = b − t`, scaled if the project size differs from
the CourseCraft course size.

## Sentinels ✅

Many numeric fields are always written, with an out-of-band value for "not set / inherit":
`-1`, `-2147483648` (`i32::MIN`), `±3.4028235E+38` (`f32::MAX`), `NaN`, and the nil GUID. A reader
must treat these as "absent", not as huge numbers, and must parse floats in the invariant culture
(dot decimal, `E` exponent).

## Objects (`shapeLst/*`)

The element name is the object kind; `typeName` refines it (empty for most).

| Element | Reading | Status |
|---|---|---|
| `textBox` | text box | ✅ |
| `ph` | placeholder (on masters, layouts and slides); `ph@type` = `title`, `body`, `text`, `cstm`, with `subType` | 🟡 |
| `btn`, `btnPh` | button; button placeholder | ✅ |
| `rect`, `roundRect`, `oval`, `line`, `freeForm`, `checkMark`, `multiply`, … | preset shapes; geometry in `prstGeom` › `<preset name>` | 🟡 |
| `importedVector` | vector graphic (an icon when `typeName="Icon"`) | ❓ geometry |
| `group` | group; children listed in `childLst` › `g` (GUID refs) 🟡 | 🟡 |
| `radio` | choice in a question (radio or checkbox), `grpId`, `parentG` → interaction | ✅ |
| `multiChoiceIntr` | the question interaction (see "Questions") | ✅ |
| `rsltsIntr`, `rsltBtn` | results slide interaction and its buttons | 🟡 |
| `feedBackBtn`, `feedbackTextBox` | objects on feedback layers | ✅ |
| picture, audio, video, web object, character, slider, dial, hotspot, text entry, drag/drop, … | ❓ not yet sampled | ❓ |

### Common object attributes 🟡

`g`, `verG`, `id`, `name`, `zOrder`, `acc` (accessibility: visible to screen readers ❓), `handCur`
(hand cursor), `initState` (initial state name, empty = Normal), `state`, `rot`, `opac`, `shdw`,
`horzAlign`, `vertAlign`, `defHorzAlign`, `wrap`, `autoFit`, `textDir`, `rtl`, `scrollOverflow`,
`style` (→ default style), `editCtx`, `timeManagerVisibilityLocked`.

### Common object children 🟡

`tmProps`, `tmCtxLst` (timeline), `childLst`, `trigLst`, `stateLst`, `bG` (fill, line, shadow, 3D),
`sldSz`, `loc`, `animEffect` (entrance/exit/motion ❓, empty in samples), `hLink` (link →
`trigG`), `text`, `propBag`, `prstGeom`, `dialData` (dial/slider binding, `dialType="None"` for plain
objects), `langText`, `langAltText` (alt text), `textMargin`, `bounds`, `resize` (autofit font
`fontNm`, `fontSz`), `margins`, `parLst`, `plain`, `localizedPlainText`, `issues` (accessibility
checker results ❓), `hLinkLst`.

## Text ✅

Rich text is **an escaped XML document stored as the text content of `text`** (the same pattern
appears in states). Unescape, then parse it as a second document:

```
Document › Content › Block (paragraph) › Style@Justification…
                                       › Span@Text › Style@FontSize, FontFamily, Bold, …
```

A `Block` is a paragraph with its own `Style`; a `Span` is a run whose characters are in the `Text`
attribute and whose formatting is a child `Style`. Unset properties inherit from the object's
default style and then the master's text styles 🟡. The full set of `Style` attributes (colour,
underline, bullets, spacing, hyperlinks, variable references) is 🟡/❓ and grows with samples.

`plain` holds the same text without formatting (useful for search, titles and a fallback) ✅. Font
names `+minor` / `+major` refer to the master's `fonts@minor` / `fonts@major` ✅.

Mapping: `Block` → CourseCraft paragraph, `Span` → `TextRun`, `Justification` → `align`.

## Fills, lines, colours 🟡

`bG` (objects) and `bg` (surfaces) hold `lineStyle` (`w`, `dash`, `cap`, `join`, `cmpnd`, `arrow`
begin/end), `gradOvrlyFill` (`type`, `angle`, `stops/stop@pos` 0–100 each with `clr`), `shdw`, and
optionally `frmt3d` / `rot3d`. Colours (`clr`) use the **DrawingML colour model** from ECMA-376
Part 1: `srgbClr@val` or `schemeClr@val` with transforms (`tint`, `shade`, `satMod`, `lumMod`,
`alpha`, values in 1/1000 %). Scheme names come from the master's `clrLst`: the Office twelve
(`dk1` `lt1` `dk2` `lt2` `accent1–6` `hlink` `folHlink`) plus application slots (`control1`,
`custom1`, `custom2`, `correct`, `incorrect`). Because the colour model is a public standard,
`coursecraft-pptx`'s colour code is the natural place to share.

## Timeline ✅

Times are **milliseconds** (ISO 8601 durations such as `PT0S` / `PT1H` appear in trigger and quiz
fields).

- `tmProps@min` = slide (or layer) duration, `cur` = playhead, `visible`, `hideAll`; `markers`
  holds cue points.
- Each object has `tmCtxLst` › `tmCtx` / `txtTmCtx` with `start`, `dur`, `untilEnd` (show until the
  end), `alwysShw` (always show), `assetStart`, `min`, `max`, `hasMax`.

Mapping: `start` / `dur` → the object's timeline entrance and exit in `course.json`.

## States ✅

`stateLst` holds one surface per state (`state`, or `radioShapeState` for choices), each with its own
`name` (`Normal`, `Hover`, `Down`, `Disabled`, `Selected`, `Visited`, custom names) and its own
`shapeLst` containing a **full copy of the object** as it looks in that state. This is why files grow
quickly: every state repeats every style field. Mapping: `course.json` states with per-state
overrides (diff the state copy against the base object).

## Layers ✅

`sldLayerLst` › `sldLayer` (or `feedBackLayer`) is a surface with its own `shapeLst`, `trigLst` and
timeline, plus layer properties:

| Attribute | Reading | Status |
|---|---|---|
| `modal` | prevent clicking the base layer | 🟡 |
| `pause` | pause the base layer's timeline | 🟡 |
| `stop` | ❓ (seen `true`) | ❓ |
| `hideEnd` | hide the layer when its timeline ends | 🟡 |
| `top` | ❓ (layer drawn on top?) | ❓ |
| `seek` | seekbar behaviour (`auto`, `n`) | 🟡 |
| `presentAs` | `Layer` or `Dialog` | 🟡 |
| `labeledBy`, `describedBy` | accessibility: objects that label/describe the dialog | 🟡 |
| `choiceG` | on feedback layers: the choice this feedback belongs to | 🟡 |

Mapping: `course.json` layers; `presentAs=Dialog` → a modal layer with an accessible name.

## Triggers ✅

`trigLst/trig` with `g`, `name`, `type` (`user` = author-made; `internalEdit` = generated by a
question and kept in sync by the tool 🟡), `edit`, `group`, `copiedG`. Each holds one `data` and one
`condLst`.

`data` carries **all** possible parameters on every trigger, most of them empty:

| Field | Reading |
|---|---|
| `@event` | `OnClick`, `OnStart` (timeline starts), `OnNextButtonClick`, … (full list ❓) |
| `@action` | `jumpToSlide`, `showSubSlide` (show layer), `hideSubSlide` (hide layer), `submitInteraction`, … (full list ❓) |
| `@actSubType` | target shorthand: `next`, `prev`, `me` (this layer/object), … |
| `@enabled` | trigger on/off |
| `keyPress` | key and case for key events |
| `slide`, `scene`, `sldLayer` | targets (`sldLayer@showG` → layer `g`) |
| `shape` | state change and state conditions (`setStateName`, `stateName`, `stateLst`, drag-drop, hover, intersect lists) |
| `other` | variable ops (`op`, `useVar`, `varVal1`, `dblVal`, `boolVal`), URL `open`, `email`, `js`, timer (`time`), cue point, random range |
| `SeekTimeline`, `video`, `audio`, `interaction`, `clickLst`, `frame` | media, timeline and interaction targets |

`condLst/trigCond` holds conditions: `op` (`eq`, `lt`, `gte`, …), `andOr` (joins with the previous
condition), `dataType` (`var` = compare two variables, others ❓), `varG` / `varG2`, literal values
(`strVal1`, `floatVal1`, `boolVal`, …), and a nested `shapeState` for "object is in state" tests.

The ordering and evaluation rules of triggers are **runtime semantics**; they are what
`docs/spec/triggers.md` describes for CourseCraft, and any mismatch found while importing is a
mapping note, not a runtime change.

## Questions 🟡

A question slide holds a `multiChoiceIntr` (the interaction) plus one `radio` per choice, a title
`textBox`, and one `feedBackLayer` per feedback (correct, incorrect, try again, per choice).

- `multiChoiceIntr/intrProps`: `feedbk` (`choice` = per-choice feedback, ❓ others), `score`
  (`intr` = by question), `corPts`, `incPts`, `attempts` (`one`, ❓ numbers / `unlimited`),
  `shuffle`, `skip`, `branch`, `subm` (submit by `plyr` = player button), feedback layer refs
  (`corFbG`, `incFbG`, `tryFbG`, `resultFbG`, `reviewFbG`), `titleBoxG`, `showTip`, `revNav`.
- `childLst` lists the choices' GUIDs (order = authored order).
- `radio/scoreData`: `correct`, `pts`, `feedBkG` (→ its feedback layer), `showFeedBk`, `shuffle`.
- The tool generates `internalEdit` triggers for submit and feedback; an importer can rebuild them
  from `intrProps` instead of copying them.

Only the multiple-choice kind has been sampled. Every other kind (multiple response, true/false,
fill-in, matching, sequence, hotspot, drag-and-drop, numeric, survey, freeform) is ❓. Mapping:
`course.json` questions.

## Masters, layouts and the theme 🟡

- `story/theme/theme.xml` has `mstrIdLst` (ordered master relationship ids) and `assetLst`.
- `master` adds `fonts@name,major,minor`, `clrLst` (named colour scheme, see "Fills"),
  `layoutIdLst` (ordered layout relationship ids) and, on the content master, `textStyles`.
- Feedback masters (`role="Feedback"`) hold the layouts used by question feedback layers
  (`Correct`, `Incorrect`, `TryAgain`…), which is how a feedback layer gets its look.

Mapping: `course.json` slide masters and templates, palette and named text styles.

## Other project parts 🟡

- `story/playerProps.xml` (`player` root): the player frame: fonts and scale, which controls show
  (seekbar, volume, captions, settings, fullscreen, playback speed, search in menu), menu flow,
  button types, chromeless mode, colour schemes (named colour groups), custom colours, logo alt
  text, timer format. Mapping: `course.json` theme `player` settings, by feature.
- `story/viewProps.xml`: editor grid, snapping and guides (editor-only; import to editor
  preferences or ignore).
- `story/defaultStyles.xml`: `defStyle` entries (by `name`, with `qsG` quick-style refs) giving
  default fill, line, text colour and font for new objects. Needed to resolve inherited formatting.
