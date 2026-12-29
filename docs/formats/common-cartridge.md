# Common Cartridge export (`.imscc`)

`crates/publish/src/cartridge.rs` writes a course as an IMS Common Cartridge 1.1: content an LMS
imports and holds itself, not a package it plays. There is no player in it, so nothing is
tracked by CourseCraft; the LMS scores its own quizzes.

## What is written

| Course | Cartridge |
|---|---|
| Scene | A module, named after it. A scene with nothing to show gets none |
| Slide | A web page, `pages/NNN.html`, with its text (paragraphs, lists, bold, italic, links), tables, charts (as data tables), pictures with their alt text, sound and video with all caption tracks, and links to the pages and files that a plain click opens. Objects come in focus order. Layers follow under their name |
| Slide notes, captions, saved transcripts | A folded Transcript section |
| Question | An item in the scene's quiz, `quizN/assessment.xml` (QTI 1.2, Common Cartridge profile), with what its slide shows above it and its feedback layers as feedback. The quiz stands where the scene first asks something |
| Question bank | Every eligible question (skipping `draw.never` and its `draw_group` peers), once, in the first scene that draws it |
| Resources, Glossary | A page each, in a last module named after the course |
| Media | Prepared as for a Web package (output quality, removed parts rendered out); only the files a page or quiz shows |

Questions map like this: multiple choice, multiple response and true or false stay as they are
(true or false keeps its kind only with the plain words True and False, because an LMS shows its
own words); fill in the blank stays a typed answer; a number question whose answers are all exact
becomes a typed answer. Layers that are not the question's feedback, such as a hint or a
solution, are left out, because the learner would read them with the question. Matching, sequence, drag and drop and word bank questions become one
multiple-choice question per pair, step, item or blank, sharing the points. Weights are whole
numbers up to 99 that keep the proportion of the points; a practice question weighs 0.

## What is left out

`cartridge_notes` lists it, with the slides it is about. The Publish window shows the list under
**What changes in a cartridge**, and the CLI prints it as warnings: triggers and slide links,
animations, random draws, partial credit and wrong-answer penalties, inputs, web folders and
Lottie, trims, live variables (text keeps the starting value), background music, and questions
with no quiz form (hotspot, number ranges, surveys, essay, freeform), which become plain pages.
Also: what the slide master shows, buttons that open no web page, shapes without text, icons and
spotlights, shuffled answers, attempt limits, time limits, try again layers and the other layers
of a question's slide. Colours, fonts, positions and the player are the LMS's own matter, and the
window says so.

## Safety

- All text is escaped, and characters XML cannot hold are dropped.
- A link is written only for `http`, `https` and `mailto`.
- Questions are capped at 32 MB in total, counted before they are written: one question can
  become many, each with every answer.

## Details an LMS needs

- `imsmanifest.xml` is the first file of the zip. Only web content has an `href` on its resource.
- Files in a quiz are named from `$IMS-CC-FILEBASE$`. Sound in a quiz is a plain link, and video
  has a link beside its player, because some systems find a quiz's files only in links and
  pictures.
- True or false answers are named `true` and `false`; feedback text sits in a `flow_mat`; each
  answer of a single-choice question has one rule with everything said to it; the right answers
  of a multiple response carry `case="Yes"`.
