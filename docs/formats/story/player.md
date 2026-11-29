# Player and theme settings: format notes and gap analysis

What a `.story` project saves about its **player** (the frame around the slides) and its **theme**
(colours and fonts), where the same settings appear in a published package, what CourseCraft can
represent today, and what the importer does with each. The goal of this page is the input for the
rewrite of CourseCraft's player settings, so it lists gaps on both sides: settings the importer
drops, and settings the course model has no field for.

Marks follow [README.md](README.md#confidence-markers). The notes come from one project and its
published SCORM 1.2 package, compared field by field; nothing is confirmed by a differential sample
yet (sample 17 in [knowledge-roadmap.md](knowledge-roadmap.md) is still open).

## Where the settings live

### In the `.story` package

| Part | What it holds | Mark |
|---|---|---|
| `story/playerProps.xml` › `player` | The player: root attributes (name, the player it was built from, player font and caption font for the classic and the modern player, `fontscale`, `captionFontScale`, `restrictbuttons`) | 🟡 |
| › `control_options/optiongroups/optiongroup` | Six groups of named options: `sidebaroptions` (title on/off and text, logo on/off, sidebar on/off, side, starts closed, the tabs `outline` / `resources` / `glossary` / `transcript` with the group each sits in, timer on/off and format, presenter video and its height), `menuoptions` (`flow`, `wraplistitems`, `tooltips`, `autocollapse`, `autonumber`, `enableresultsicons`), `controls` (`volume`, `seekbar` with `readonly` / `readonlyOnce`, `pauseplay`, `replay`, `search`, `closed_captions`, `settings`, `fullScreenToggle`, `playbackSpeedControl`), `bottombaroptions` (`bottombar_enabled`), `buttonoptions` (`next` / `previous` / `submit`: `icon` or text), `ccOptions` (caption placement, background and text colour with alpha, text shadow) | 🟡 |
| › flat elements | The same switches again as single elements (`ShowVolumeControl`, `ShowSeekBar`, `MenuFlow`, `NextButtonType`, `TimerFormat`, `chromeless`, …), some in two spellings. They agree with the option groups in the sample; which one wins is ❓ | 🟡 |
| › `colorscheme`, `unifiedcolorscheme` | The chrome colours of the classic and of the modern player: about 20 named groups (`base`, `button`, `menu`, `outline`, `seekcontrol`, `volume`, `settings`, `tabs`, `window`, `checkbox`, `scrollarea`, `accessibility` focus ring, `HTML` page ground, …), each a list of named fills | 🟡 |
| › `customColors` | The modern player's own colours: an accent (`brandhighlight`, linked to a theme colour such as Accent 1) for dark and light, and the page background | 🟡 |
| › `themeKind`, `playerType` | `light` / `dark`; `unified` (modern) / classic | 🟡 |
| › `navigationsettings` | `forcescroll`, `allowfinishwithoutanswering`; `browsersettings` (browser size, classic and modern player sizing `Locked` / `Scaled`, `preventUpscale`, phone and tablet orientation, open in new window); `resumesettings` (`restartresume`: `Prompt` and others, `ignorecookie`) | 🟡 |
| › `textlabels` | The player's own strings with a language name and code: a few hundred `string@id` entries (`KnownPlayerString.…`) | 🟡 |
| › `accessibilitysettings`, `logo`, `logoAltTextOptions`, `courseThumbnail` | Skip navigation; the logo and course thumbnail as media references; the logo's alt text | 🟡 |
| › `resources`, `glossary`, `links` | The Resources tab (description and items), glossary terms, top-bar links | 🟡 |
| `story/story.xml` › `quizMgr` | Tracking mode (`Results`, `Slides`, `Trigger`), slides-viewed count and unit, finish action (close window or open a URL), quiz pass score, question defaults (points, attempts, shuffle) | 🟡 |
| › `propLst/prop@id=3` | Publish state as an embedded XML document: last target, LMS (`Scorm1_2` and edition, `reporting` such as `CompletedIncomplete`, lesson id, LRS options), output quality | 🟡 |
| › `languages`, `defaultVoice` | Primary language; text-to-speech voice | 🟡 |
| slide › `navData` | Per slide: which player controls show (`prev`, `next`, `submit`, `menu`, `res`, `glos`, `notes`, `seek`, `replay`, `play`, `search`, the swipe gestures, the lightbox close button) and `default` (meaning ❓: true on every slide seen) | 🟡 |
| master › `clrLst`, `fonts` | The theme: 17 named colours (`dk1`, `lt1`, `dk2`, `lt2`, `accent1`…`accent6`, `hlink`, `folHlink`, `control1`, `custom1`, `custom2`, `correct`, `incorrect`) and a font pair (`major` for headings, `minor` for body). **Each master carries its own**, so a project mixes themes | 🟡 |
| master › `textStyles` | Normal Text and Heading 1–4 | 🟡 |
| `story/theme/theme.xml` | Only the list of masters and a media library copy; no colours or fonts of its own | 🟡 |

### In a published package

The published output keeps the same settings, resolved, in `story_content/frame.xml` and as JSON in
`html5/data/js/frame.js` (the player reads the JSON). What changes on the way:

- Each distinct set of per-slide controls (`navData`) becomes one **control layout** with every
  control on or off, named by a code string; layouts pick a font, colour scheme and string table. 🟡
- Option values are resolved: caption placement becomes a number, the caption font is filled in,
  the tabs list keeps only the tabs that are on, grouped by place. 🟡
- `colorschemes`, `string_tables` (the strings in the course language) and `fonts` are copied in;
  `resource_data`, `glossary_data`, `transcript_data` and `nav_data` (the menu tree) carry the content. 🟡
- `html5/data/js/data.js` holds the player variables (`menu…`, volume, captions, full screen) and
  the slides; `meta.xml` holds title, description, duration and the authoring version. 🟡

Reading the `.story` is enough for import: everything in the published frame is derived from it.
The published frame is useful as a check of how a value is resolved.

## What CourseCraft has today

| Area | Course model | Editor |
|---|---|---|
| Chrome strip | `player.show_bar`, `show_nav`, `show_menu`, `show_seekbar`, `show_speed`, `show_fullscreen`, `show_title`, `show_volume`, `show_captions`, `show_transcript`, `logo` | Course settings › Player chrome |
| Navigation | `player.navigation` (free / restricted / locked), `player.next_requires`, `player.seekbar` (free / locked / until the timeline ends) | Course settings |
| Per slide | `slide.player`: `show_bar`, `show_nav`, `show_seekbar`, `show_menu`, `next_requires` | Slide properties, Use on all slides |
| Chrome colours | `theme.player.bar`, `theme.player.bar_text` | Theme dialog › Player chrome |
| Theme | `theme.accent`, `background`, `text`, `font`, `heading_font`, `palette` (up to 12 named colours); `text_styles` | Theme dialog |
| Strings, language | `strings` (overrides for 64 chrome strings), `language` | Course settings › Language (strings: no editor, M43) |
| Content tabs | `resources`, `glossary`; the menu from scenes and `hide_from_menu` | Resources, Glossary |
| Tracking, LMS | `quiz.passing_percent`, `tracking` (slides viewed, quiz), `publish.standard`, `publish.lms_status` | Course settings › Tracking, Publish |

The player draws one fixed layout: a floating control strip at the bottom and an outline drawer, on
a neutral ground, with the theme accent for highlights. It has no sidebar position, no top bar,
no light or dark choice and no chrome font of its own. The parity table row "Player colours
light/dark" (marked ✅ in [feature-parity.md](../../ui/feature-parity.md)) overstates it: the model
holds the bar fill and bar text colours and takes the accent from the theme, with no light or dark
choice.

## What the importer does today

| Setting | Imported | Result in CourseCraft |
|---|---|---|
| Quiz pass score, tracking by results or slides viewed | ✅ | `quiz`, `tracking` |
| Player strings | only as defaults for feedback titles | `strings` and `language` stay empty |
| Slides hidden from the menu | ✅ | `hide_from_menu` |
| Master text styles | ✅ | `text_styles`, and each text's own look |
| Master colours and fonts | used to resolve each object's colours and fonts | `theme` stays at CourseCraft's defaults (Inter, blue accent) |
| Everything in `playerProps.xml` but the strings | ❌ | `player` stays at CourseCraft's defaults |
| `navData` per slide | ❌ | no `slide.player` |
| Resources, glossary | ❌ | empty |
| LMS publish settings | ❌ | `publish` empty |

So an imported course always opens with CourseCraft's full default chrome: strip on, Previous /
Next on, menu, seekbar, volume, captions and title on. A project that hides the bottom bar and every
control, and moves with its own on-slide buttons, gets a second set of navigation on top of its own.

## Gap table

`Map` means the course model already has the field and only the importer is missing. `Model` means
the course model (and the player) needs a new field first. `No` means we do not plan an equivalent.

### Layout and controls

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| `bottombar_enabled` | `player.show_bar` | Map |
| `controls/volume`, `closed_captions`, `fullScreenToggle`, `playbackSpeedControl` | `show_volume`, `show_captions`, `show_fullscreen`, `show_speed` | Map |
| `controls/seekbar` + `readonly` / `readonlyOnce` | `show_seekbar` + `seekbar` locked / until the timeline ends | Map (the exact match of `readonlyOnce` is ❓) |
| `controls/pauseplay`, `replay` | — (play/pause is always in the strip; no replay button) | Model |
| `controls/search` (menu search) | — | Model |
| `controls/settings` (settings panel: captions, speed, accessible text, zoom) | — | Model |
| `sidebar_enabled`, `sidebarpos`, `closed` | the drawer; no side, no "starts open" | Model |
| `title_enabled`, `title_text` | `show_title` shows the slide title; no course title text | Model |
| `logo_enabled`, `logo`, logo alt text | `logo`; no alt text | Map (logo media) + Model (alt text) |
| tabs: `outline`, `resources`, `glossary`, `transcript` and their place (sidebar or top bar) | `show_menu`, `show_transcript`; resources and glossary show when they have content | Map (on/off) + Model (place) |
| `buttonoptions`: Previous / Next / Submit as icon or text | — | Model |
| `time_enabled`, `time_format` (elapsed, remaining, both) | — | Model |
| presenter video in the sidebar | — | No for now |
| `chromeless` | close to `show_bar: false` with the drawer off | Map, ❓ |
| `kbshortcuts`, `skip_nav_enabled`, `accessibilitysettings@skipnavigation` | — | Model (accessibility) |

### Menu

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| `menuoptions/flow` free / restricted / locked | `player.navigation` | Map |
| `autonumber`, `wraplistitems`, `tooltips`, `autocollapse`, `enableresultsicons` | — | Model |
| `toc` tree: custom titles, nesting, `expanded` | menu built from scenes and slides | Model (custom menu) |

### Per slide

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| `navData@prev`, `@next` | `slide.player.show_nav` (one switch for both) | Map, Model (separate Previous / Next) |
| `navData@menu`, `@seek` | `slide.player.show_menu`, `show_seekbar` | Map |
| `navData@submit` | — (questions submit from their own button) | Model |
| `navData@res`, `@glos`, `@notes`, `@replay`, `@play`, `@search`, gestures, `@ltBxClse` | — | Model |

### Look

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| `themeKind` light / dark | — | Model |
| `customColors` accent (often linked to a theme colour) | the chrome takes `theme.accent` (focus, seek progress, start gate) | Map (resolve the linked theme colour) |
| `customColors/pageBackground`, `HTML` page ground | the player ground is fixed | Model |
| the full colour schemes (about 20 groups) | `theme.player.bar`, `bar_text` | Model (a short list of roles, not every group) |
| player font, `fontscale` | — | Model |
| captions: font, size (`captionFontScale`), placement, colours, shadow | — | Model |
| `playerType` classic / modern | one player | No |

### Browser, resume, finish

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| player size `Scaled` / `Locked`, `preventUpscale` | always scales to fit, letterboxed | Model (`preventUpscale`) |
| phone and tablet orientation | — | Model, with device preview (M43) |
| open in a new window, browser size | — | No for now |
| `resumesettings@restartresume` (prompt, always, never) | always resumes; web has Start over | Model |
| `allowfinishwithoutanswering` | — | Model |
| `quizMgr@finishAction` close window / URL | Add Finish button | Model (finish action) |

### Theme

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| master `fonts@major`, `@minor` | `theme.heading_font`, `theme.font` | Map (from the most used master) |
| master `clrLst` (17 named colours) | `theme.palette` (12), `theme.accent`, `text`, `background` | Map, with a rule for 17 → 12 |
| one theme per master | one theme per course | Model, or keep the most used master's theme |

### Text, content, publish

| Storyline setting | CourseCraft | Gap |
|---|---|---|
| `textlabels` strings and language code | `strings` (64 keys), `language` | Map for the keys that match; Model for the rest |
| `resources` (description, items) | `resources` | Map |
| `glossary` terms | `glossary` | Map |
| top-bar `links` | — | Model, or fold into resources |
| `courseThumbnail` | — | Model |
| LMS type and `reporting` | `publish.standard`, `publish.lms_status` | Map |
| lesson id | course id | Map, ❓ |
| report to an LRS | — | M43 |
| output quality | — | M43 |

## Next steps

1. **Import what already maps** (no model change): bottom bar and controls, seekbar mode, menu flow,
   per-slide `navData` that has a field, theme fonts and colours from the most used master,
   resources, glossary, strings that match a chrome key, language, LMS publish settings.
2. **Rewrite the player settings model** around the gaps marked Model: layout (sidebar or strip,
   side, starts open, title text), separate Previous / Next / Submit with icon or text, chrome
   colours by role with light and dark, player font, captions style, timer, resume prompt, finish
   action, accessibility switches. Decide how a per-master theme maps onto a per-course one.
3. **Close the open questions** with sample 17 (one player option at a time): which of the
   duplicated switches wins, `navData@default`, `readonlyOnce`, `chromeless`.
