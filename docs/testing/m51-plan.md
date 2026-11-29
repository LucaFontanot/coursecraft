# M51: "Why?" panel, Logic Guard, LMS test panel and Course Autopilot

Goal: help authors trust their course. They should be able to see why an interaction did or didn't happen, and catch broken logic before publishing. They should also see exactly what an LMS will receive, and get an automatic proof that pass, fail and resume work. All of this is built on top of what exists today.

**The main promise: Preview for people who just want to watch stays exactly as it is.**
- The new Preview panels are hidden by default, like today's Variables (F3) and Effect log panels.
- With them closed, Preview behaves, looks and performs the same as before.
- Closed panels never connect to a pretend LMS.

Rules for every step:
- **Golden rules from AGENTS.md:**
  - never crash;
  - everything is a command;
  - one runtime, in `coursecraft-logic`;
  - layering is enforced;
  - wasm keeps working.
- **Clean-room wording:** describe behaviour in our own words, and never copy another product's names, UI or look.
- **Patent watch list:** see `docs/contributing.md`. The LMS work uses only data-model elements that the SCORM, xAPI and cmi5 specs define. Never ask an LMS for undefined elements.
- **Strings:** every user-facing string goes through `tl!`.
- **Spec updates:**
  - A runtime behaviour change updates `docs/spec/triggers.md`. None is expected: tracing is observe-only.
  - Editor UI changes update `docs/ui/` (`shell-panels-dialogs.md`, `ribbon.md` if the ribbon changes) and `feature-parity.md` with its summary counts.
- **Changelog:** add `CHANGELOG.md` lines under `## Unreleased`, in plain words.
- **Existing behaviour:**
  - Published courses and `simulate` output stay byte-identical.
  - The runtime does no extra allocation or work when tracing is off.
- **Tests:**
  - Logic and LMS logic get unit tests.
  - Editor changes get headless egui_kittest UI tests.
- **Roadmap:** if `docs/roadmap.md` lists a planned Preview "Inspect" item (M43), mark it covered by this milestone.

## Step 1: Observe-only trigger tracing in the runtime

Add an opt-in trace to `coursecraft-logic`. For example, `Player::handle_traced(&mut self, input, &mut Trace)`, or an optional observer. The trace records, in order:
- each input, such as a click, key, timer, cue or media end;
- for each trigger the input could fire, whether it ran or was skipped, with the reason.

Reasons to record:
- the condition was false, naming the failing part and the live values (for example "Score ≥ 5, Score is 3");
- the trigger is disabled;
- the object is hidden or not interactive;
- a layer that blocks clicks on the base slide is open;
- an earlier trigger on the same event jumped away or exited, so later ones never ran;
- the timing window has passed;
- the object is in a state that suppresses the action.

Rules:
- Normal `handle` must stay unchanged and allocation-free.
- Published courses and `simulate` output must be byte-identical.
- Cap the trace size per input.

Tests:
- A button with a false condition records "skipped: condition", with the values.
- A trigger after an unconditional jump records "never reached".
- A disabled trigger is recorded as such.
- A click blocked by a modal layer is recorded.
- A run with tracing off produces identical effects to today.

## Step 2: "Why?" panel in Preview

A new, hidden-by-default side panel in the Preview window. It sits next to the Variables (F3) and Effect log panels and uses the same toggle pattern: a button in the Preview strip plus a key. Pick a free key, such as F4, and list it in the Shortcuts dialog.

While it's open, Preview uses `handle_traced`. While it's closed, Preview uses plain `handle`.

**What the panel shows**
- A plain-language story, newest first. For example:
  - "You clicked **Next button**."
  - "Trigger 1 ran: jumped to slide 4."
  - "Trigger 2 was skipped: needs Score ≥ 5, Score was 3."
- Clicking an object that does nothing still adds a line. For example, "You clicked **Picture 2**: it has no triggers," or "…a layer is blocking clicks on the slide."
- Each trigger line has a link to that trigger in the editor. The link selects the slide and the object and opens the Triggers tab. The Preview window stays open.
- A **Clear** button empties the list.

**Rules**
- Clicking inside the course always behaves as normal. The panel only watches.
- The panel never changes play.

**Tests**
- The panel is closed by default.
- With the panel closed, Preview draw items and effects are identical to today.
- Opening the panel and clicking a button with a false condition shows the skip reason.
- The link opens the trigger.
- The key toggles the panel.
- The layout stays inside the Preview window at its minimum size.

## Step 3: Logic Guard (logic checks in Check Course and before publishing)

Add pure warning checks in `coursecraft-course`, next to the existing checks in `validate.rs`. Show them in Check Course and in the publish pre-flight. They also appear in `coursecraft-cli validate` and over MCP, the same way other warnings do.

**What to catch**, in plain-language warnings with the trigger or object path:
- a trigger after an unconditional Jump or Exit on the same event, which can never run;
- a layer that no trigger, question or cue ever shows;
- a layer that blocks clicks on the slide and has no way to close or leave;
- a variable used in a condition (or by a Next button that unlocks) that nothing ever changes;
- a jump, or a lightbox, to a slide or scene that no longer exists;
- a slide nobody can reach;
- two Show layer triggers on one event where the second hides the first;
- a key trigger on a key that the focused control always takes, such as Space on a button.

**Avoiding false alarms**
- Ignore disabled triggers.
- When the course uses Run JavaScript, soften "never changes" to a note saying JavaScript may change it.
- Don't repeat warnings that already exist; reuse them.

**One-click fixes, where safe.** Each fix is one existing engine command and one undo step. Examples:
- "Move before the jump" uses `trigger.move`.
- "Keep other layers visible" uses `layer.update`.

**Performance:** checks are linear in the number of triggers and objects. They don't run on the fast `is_playable()` or undo paths.

**Tests:** one positive test and one negative test per check, plus a fix-button test showing a single undo step.

## Step 4: LMS test panel in Preview

A new, hidden-by-default "LMS" panel in Preview, using the same toggle pattern. Pick a free key such as F6.

While it's open, Preview's effects run through the real LMS bridge (`crates/lms`: `LmsBridge` and `XapiBridge`) into the strict pretend LMS (`crates/strict-lms`: `Scorm12`, `Scorm2004` and `XapiLrs`). These already exist and are wasm-safe.

**What the panel shows**
- A format picker: SCORM 1.2, SCORM 2004, cmi5 or xAPI. It defaults to the course's publish setting.
- Live, in plain words:
  - completion;
  - passed or failed;
  - score;
  - where the learner is;
  - the resume data size, as a bar against the 4,096-character SCORM 1.2 limit;
  - the latest question answers that were reported;
  - any rule the pretend LMS rejected, highlighted.
- A small "raw calls" expander for experts.
- **Close and reopen:** ends the session and relaunches through the real resume path, then shows whether the learner came back to the right place with the right answers.

**Rules**
- With the panel closed, Preview doesn't create the bridge.

**Tests**
- The panel is closed by default.
- With the panel closed, nothing changes.
- With it open, passing a quiz shows passed and the score.
- Close and reopen resumes on the same slide with the variables restored.
- An oversized resume payload shows the warning.
- Each format shows its own status words.

## Step 5: Course Autopilot

A **Test course** button in the Publish dialog's pre-flight area, and a matching command: `coursecraft-cli prove <course>`. Add an MCP tool too.

It plays the course by itself, off the UI thread on desktop, or in chunks on wasm. It uses `coursecraft-logic` with ordinary inputs and the strict pretend LMS, and runs these learners:
- one who answers everything right;
- one who answers everything wrong, and retries if retry exists;
- one who leaves halfway and resumes;
- for question banks, several draw seeds. Default 10, with a cap.

It then reports in plain words, for example "Pass works ✓, Fail works ✓, Resume returns to slide 7 ✓, …", with peak resume-data size and any LMS rule problems. When a learner gets stuck, the report names the slide and links to it.

Things it can't solve automatically get the label "needs a manual test" rather than counting as failures:
- free-form questions;
- questions graded by a variable or state;
- Run JavaScript.

**Limits:** cap steps, seeds and time per run, so a huge branching course never freezes the editor.

**Tests**
- A sample course passes all three learners.
- A course whose Results slide can't be reached reports "stuck" with the slide.
- A course that overflows resume data reports it.
- The CLI exit code is 0 on success and 1 on failure.
- `docs/cli.md` documents `prove`.

## Step 6: Gate, player build, perf and report

These are driver steps. The perf check must show:
- Preview frame time with all new panels closed is unchanged against main;
- `simulate` output is byte-identical on the examples.

## Owner's manual checks

- Open Preview with no panels: it looks and behaves exactly as before.
- Open the "Why?" panel and click a button whose condition is false: it tells you why nothing happened, and the link opens the trigger.
- Check Course flags a trigger placed after a Jump, and its fix button moves it.
- Open the LMS panel, pass the quiz, and press Close and reopen: you're back where you left off.
- Press Test course in Publish: it reports pass, fail and resume.

## Reviewer notes

- **Tracing must be observe-only.** Any difference in effects with tracing on or off is a blocker.
- **Panels closed means today's Preview.** No bridge and no trace.
- **No duplicate grading or navigation logic** outside `coursecraft-logic`.
- **Logic Guard false positives:** check against all `examples/`. They should produce no new warnings unless a warning is genuinely right; list any that appear in the report.
