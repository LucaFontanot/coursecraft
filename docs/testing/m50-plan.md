# M50: Quick fixes, a command search (Ctrl+K) and live hover previews

Goal: new testers are arriving from Reddit. Fix the small bugs and rough edges that five read-only review agents found, then add two editor improvements that make CourseCraft quicker to use: a search box for every action (Ctrl+K) and live previews on the slide when hovering gallery choices.

Rules for every step:
- **Golden rules from AGENTS.md:**
  - never crash;
  - everything is a command;
  - one runtime, in `coursecraft-logic`;
  - layering is enforced;
  - wasm keeps working.
- **Clean-room wording:** describe behaviour in our own words. Never copy another product's names, UI or look.
- **Strings:** every user-facing string goes through `tl!`.
- **Spec updates:**
  - A runtime behaviour change updates `docs/spec/triggers.md` in the same step.
  - A model change updates `docs/spec/course-model.md`.
- **Editor UI changes:** follow `docs/ui/` and update its status tables in the same step: `ribbon.md` or `contextual-tabs.md`, and `feature-parity.md` with its summary counts.
- **Changelog:** add a `CHANGELOG.md` line for each user-visible change. Put it under a `## Unreleased` heading above `## 0.6.7`, and create the heading if it's missing. Use plain words and no internal ids. Group small fixes into a few readable lines rather than one line per fix.
- **Existing courses:**
  - Existing courses and `simulate` output stay byte-identical, unless a fix intentionally changes output. If it does, say so in the report.
  - The xAPI language fix in step 4 is one such intentional change.
- **Tests:**
  - Every fix adds a test that fails before the fix and passes after.
  - Logic and render changes get unit tests.
  - Editor changes get headless egui_kittest UI tests, like the existing `*_tests.rs` files in `crates/ui-egui/src`.

## Steps 1–5: quick fixes

The full list, with file and function references, is in `docs/testing/m50-quickfixes.md`. Follow these rules for every item:
- Confirm the item is real before you fix it. If it isn't, skip it and note that in the report.
- Keep each fix small and local. No refactors.

1. **Editor fixes.** These are listed under "Editor (step 1)":
   - The resize snapping and anchor drift.
   - The invisible lock badge.
   - The first-run coach marks: make them match the ribbon, localise them with `tl!`, and fix the anchor bug.
   - Undo and Redo tooltips that name the step.
   - The five copy and shortcut rough edges, including the stale "desktop-only" Start page tooltip and the incomplete Shortcuts dialog.
2. **Trigger, state and variable fixes.** These are listed under "Triggers, states, variables (step 2)":
   - Disabled triggers in Course Map.
   - Up and Down reordering, and the row numbers, when an object is selected.
   - Slide titles and cue names in place of raw ids.
   - Media and marker pickers that show only valid objects, and `Timer.<id>.Remaining` in the variable pickers.
   - Renaming a state on a member of an interactive group.
   - Checking the variable name before `+ Add`.
   - Check Course trigger links that open the Triggers tab.
3. **Learner player fixes.** These are listed under "Learner player (step 3)":
   - **Play/Pause tooltip:** it says "Space", but Space doesn't toggle playback. Either make Space toggle Play/Pause when focus is not on a control, or fix the tooltip. Making Space work is preferred. Follow the keyboard rules in `docs/spec/triggers.md` and update the spec.
   - **Captions:** keep them showing while media is paused.
   - **Screen readers:** fix the three screen-reader bugs.
   - **End screen:** add the Start over control on the ended screen, as the spec says.
   - **Contrast:** fix the white-on-accent contrast.
   - **Loading screen:** remove the background colour flash at boot.
4. **Quiz and publishing fixes.** These are listed under "Quizzes and publishing (step 4)":
   - Allow a Results slide when the questions come only from a question bank.
   - Stop hard-coding "Passing score: 80%". Add a read-only `%Quiz.PassingPercent%` built-in, use it on new Results slides, and document it in the spec.
   - Use `course.language` in xAPI, cmi5 and tincan files.
   - Respect disabled triggers in the Question panel's Submit check.
   - Remove internal ids and JSON pointers from Check Course messages.
   - Run the contrast check on all question types.
   - Remove the stale translation font disclaimer.
5. **Content and media fixes.** These are listed under "Content and media (step 5)":
   - **Right-clicking a cue:** it must not silently delete the cue. Show a small menu with Rename and Delete. Delete asks first when triggers use the cue.
   - **Re-record:** it stops the old take from playing.
   - **Recording:** it is no longer encoded twice.
   - **Reset to style:** it clears bold, size, colour and other overrides.
   - **AI dialogs:**
     - Fix the captions hint.
     - Add a Regenerate button after the script is edited.
     - Use the shared `%var%` scanner.
   - **Outline import:** it makes real bullet paragraphs.
   - **Media Library:**
     - Thumbnails keep their aspect ratio.
     - `.ttc` and `.otc` files are listed under Fonts.

## Step 6: Command search (Ctrl+K / Cmd+K)

A quick keyboard search for everything in the editor.

**Opening and closing**
- Ctrl+K (Cmd+K on macOS) opens a centred search box over the editor.
- A small search button on the ribbon strip also opens it, next to the Quick Access Toolbar or at the right end of the tab row. Pick a spot that fits `docs/ui/` and record it in `ribbon.md`.
- Ctrl+K does nothing while text is being edited inline on the canvas or in a text field.
- Escape closes the box.

**Searching**
- Typing searches, in this order of usefulness:
  - every editor action (commands from `coursecraft_engine::registry()` and the ribbon items in `crates/ui-egui/src/ribbon/spec.rs`, with their labels, help text and shortcuts);
  - slides, by title and number;
  - objects on the current slide, by name;
  - panels to open, such as Triggers, Timeline and States;
  - view toggles, such as dark/light, rulers and grid.
- Use forgiving matching, so "algn" finds Align, and add a few plain synonyms. For example, "delete" finds Remove and "picture" finds Image.
- Labels and synonyms go through `tl!`, so search works in the editor's language. English command names still match as a fallback.

**Each row**
- Shows the action's name, where it lives in the ribbon (for example "Arrange › Align"), and its shortcut if it has one. This teaches shortcuts.

**Choosing a row**
- Arrow keys move through the rows, and Enter runs the chosen one.
- Commands run through the same dispatch as the ribbon, so undo, scripting and wasm behave the same. No editing logic goes in the UI.
- A slide row jumps to that slide.
- An object row selects that object and scrolls to it.
- An action that needs input opens the same dialog or popup the ribbon would.

**Actions that can't run right now**
- They stay in the list, greyed out, with the same plain reason the ribbon shows. For example, "Select three or more objects" for Distribute.

**Recently used**
- The last few actions used from the box show first when it opens empty.
- This list is saved with the preferences, not in the course.

**Docs and tests**
- Add the feature to `docs/ui/` (`shell-panels-dialogs.md` or a fitting file) and to `feature-parity.md`.
- Add it to the Shortcuts dialog.
- Tests:
  - Ctrl+K opens and closes.
  - Typing "align" lists the Align actions.
  - Enter runs a command, and undo reverts it.
  - A slide row jumps to that slide.
  - An unavailable action shows its reason and doesn't run.
  - Ctrl+K doesn't open while editing text inline.
  - The localised label matches.
  - Search over 300 slides with 50 objects each stays under one frame (16 ms) per keystroke, in a release-mode or perf test.

## Step 7: Live hover previews on the slide

Animations already do this: hovering an animation tile previews it on the canvas without changing the course (`crates/ui-egui/src/ribbon/gallery.rs` hover tracking and `crates/ui-egui/src/anim_preview.rs`). Extend the same idea to the following galleries.

**Which galleries**
- **Themes** gallery: hovering a theme shows the current slide in that theme.
- **Theme fonts** menu (heading/body pairs): the slide shows those fonts.
- **Text styles** dropdown: the selected text objects show that style.
- **Slide layouts**, when applying a layout to the current slide: the slide shows that layout. Leave the "new slide" popup alone if previewing there makes no sense.
- **Transitions** gallery: hovering a transition plays it once, full size on the canvas, from the previous slide (or a blank) into the current slide. It loops calmly while the pointer stays.

**How it must behave**
- **Nothing changes until a click:**
  - Moving the pointer away restores the slide instantly.
  - A click commits the usual single command, which makes one undo step.
  - Hovering never marks the course as changed and never adds undo steps.
- **Performance:**
  - Never clone the whole course per frame.
  - Pass a light, temporary "preview override" into the canvas render, such as a theme, a text style for some object ids, or a layout for this slide.
  - Or cache one prepared slide, keyed by the course revision plus the hovered choice.
  - The 300-slide case must not slow down.
- **Gentle on the eyes:**
  - Wait about 150 ms after the pointer settles before previewing, so sweeping across a gallery doesn't flash.
  - Respect reduced motion and the low-end performance profile. With reduced motion, the transition preview shows its end state, or uses a simple cross-fade, instead of playing the motion.
- **Same look everywhere:** previews use the same renderer as Preview and the player, so what you see on hover is what you get.
- **A way to switch it off:** add a "Preview choices on hover" preference, on by default, for people who find it distracting.

**Docs and tests**
- Update `docs/ui/ribbon.md` and `feature-parity.md`.
- Tests:
  - Hovering a theme tile changes the canvas draw items, and moving away restores them.
  - Hovering leaves the course unchanged: same revision, not dirty, no undo entry.
  - A click commits exactly one undo step.
  - Hovering a text style affects only the selected objects.
  - The transition hover plays and stops.
  - The preference turns it off.
  - A perf probe confirms there's no per-frame course clone.

## Step 8: Gate, player build, perf and report

These are driver steps.

## Owner's manual checks

- Press Ctrl+K (Cmd+K on Mac), type "align" or "slide 3", and press Enter.
- Hover over the themes, theme fonts and transitions. The slide changes live and goes back when you move away.
- In the player, Space pauses and plays, and captions stay on while paused.
- Change the passing score in Course Settings. The Results slide shows the new number.

## Reviewer notes

- **Steps 1–5:**
  - Every fix needs a test that would fail without it.
  - No unrelated refactors.
  - Skipped items must be listed in the report, each with a reason.
- **Step 6:** the search box only dispatches commands. A command reached from the search box must give the same result and the same undo step as the ribbon.
- **Step 7:**
  - Hovering must never change the course or the undo history.
  - No full-course clone per frame.
  - Turning the preference off removes all hover previews.
- **xAPI language change:** say clearly in the report and the changelog that published xAPI/cmi5 files now carry the course language.
