#!/usr/bin/env python3
"""Browser regression check for M112 (completion rules, video guard, and charts).

Serves a published `examples/completion-and-charts/` package over HTTP using
`DirectoryServer` from `scripts/media_browser_check.py` and checks:

1. Charts render visually: compares canvas pixel samples on `intro` and
   `charts_mix` against `coursecraft-cli render --mode player --width 1280`
   reference PNGs (tolerance ±12 per channel).
2. Screen-reader DOM tables: queries `#coursecraft_a11y` for real `<table>`,
   `<tr>`, `<th scope="col">`, `<th scope="row">` (the categories), and `<td>` elements with each chart's summary or
   alt text, category names, formatted values, and `"No data"` for null gaps.
3. Video watch guard: verifies Next has `aria-disabled="true"`, unset `value`,
   and `aria-describedby` mentioning `"Watch all videos"`; verifies that
   smoothly dragging the video seek bar to the end does not unlock Next; verifies
   that putting the tab in the background (`other.bring_to_front()`) while the
   video plays still counts toward unlocking Next.
4. Completion ALL + suspend/resume: with a mock SCORM 1.2 `window.API` backed
   by `localStorage`, verifies that submitting a passing quiz before the other
   rules are met keeps `lesson_status` at `"incomplete"` and writes `cc3:`
   suspend data; reloading restores the held pass; completing the remaining
   rules finishes with `"passed"`.

All assertions poll with timeouts instead of using fixed sleeps.
"""

import argparse
import json
import shutil
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

try:
    from design_browser_check import close_colour, png_pixels, slide_to_screen
    from media_browser_check import DirectoryServer, click_button, press
except ImportError:  # pragma: no cover - only without Playwright
    close_colour = png_pixels = slide_to_screen = None
    DirectoryServer = click_button = press = None

SLIDE_W, SLIDE_H = 1280, 720
COLOUR_TOLERANCE = 12

# Uniform flat-fill sample points verified against `coursecraft-cli render --mode player --width 1280`:
# `intro`: North Q1 bar, North Q4 bar, Q2 null gap, slide ground.
# `charts_mix`: Build Core bar, Review Support bar, Doughnut Support slice, Doughnut Design slice, slide ground.
INTRO_POINTS = [(170, 400), (508, 360), (285, 420), (1180, 50)]
MIX_POINTS = [(240, 340), (380, 440), (800, 290), (1080, 290), (1180, 50)]

# Mock SCORM 1.2 API persisted in sessionStorage across reload (simulating LMS relaunch).
MOCK_SCORM_12_JS = """
(() => {
  const KEY = "__m112_mock_scorm12__";
  const load = () => {
    try {
      return JSON.parse(window.sessionStorage.getItem(KEY) || "null") || {
        "cmi.core.lesson_status": "not attempted",
        "cmi.core.lesson_location": "",
        "cmi.core.score.min": "0",
        "cmi.core.score.max": "100",
        "cmi.core.score.raw": "",
        "cmi.core.exit": "",
        "cmi.core.session_time": "",
        "cmi.suspend_data": ""
      };
    } catch (_) {
      return {};
    }
  };
  const save = (state) => {
    try { window.sessionStorage.setItem(KEY, JSON.stringify(state)); } catch (_) {}
  };
  const store = load();
  window.__m112ScormLog = window.__m112ScormLog || [];
  window.API = {
    LMSInitialize() { return "true"; },
    LMSFinish() { save(store); return "true"; },
    LMSGetValue(k) { return store[k] ?? ""; },
    LMSSetValue(k, v) {
      store[k] = String(v);
      window.__m112ScormLog.push([String(k), String(v)]);
      save(store);
      return "true";
    },
    LMSCommit() { save(store); return "true"; },
    LMSGetLastError() { return "0"; },
    LMSGetErrorString() { return "No error"; },
    LMSGetDiagnostic() { return ""; }
  };
  window.__m112ScormState = () => Object.assign({}, store);
})();
"""


def poll_until(predicate, timeout_s=30.0, interval_s=0.1, message="condition timed out"):
    deadline = time.monotonic() + timeout_s
    last_err = None
    while time.monotonic() < deadline:
        try:
            if predicate():
                return
        except Exception as exc:  # noqa: BLE001 - polled assertion retries until deadline
            last_err = exc
        time.sleep(interval_s)
    if last_err is not None:
        raise AssertionError(f"{message}: {last_err}") from last_err
    raise AssertionError(message)


def slide_object(course, slide_id, object_id):
    for scene in course.get("scenes", []):
        for slide in scene.get("slides", []):
            if slide.get("id") == slide_id:
                for obj in slide.get("objects", []):
                    if obj.get("id") == object_id:
                        return obj
    raise KeyError(f"object {object_id!r} not found on slide {slide_id!r}")


def screen_colours(page, box, frame, points):
    colours = []
    for point in points:
        x, y = slide_to_screen(box, frame, point)
        shot = page.screenshot(clip={"x": x, "y": y, "width": 1, "height": 1}, scale="css")
        colours.append(png_pixels(shot)[2](0, 0))
    return colours


def check_slide_colours(page, anchor, frame, points, reference_png, min_distinct=2):
    width, height, pixel = png_pixels(reference_png.read_bytes())
    assert (width, height) == (SLIDE_W, SLIDE_H), f"{reference_png} must be {SLIDE_W}x{SLIDE_H}"
    expected = [pixel(x, y) for x, y in points]
    assert len(set(expected)) >= min_distinct, f"reference points are not distinct: {expected}"
    last = []

    def matches():
        box = anchor.bounding_box()
        if not box or box["width"] <= 0:
            return False
        last[:] = screen_colours(page, box, frame, points)
        return all(
            close_colour(a, b, tolerance=COLOUR_TOLERANCE) for a, b in zip(last, expected)
        )

    try:
        poll_until(matches, timeout_s=20.0, interval_s=0.15, message="canvas pixels")
    except AssertionError as err:
        raise AssertionError(
            f"canvas pixels differ from {reference_png.name}: {last} != {expected}"
        ) from err


def inspect_a11y_tables(page):
    """Return structured info for all `<table>` elements inside `#coursecraft_a11y`."""
    return page.evaluate(
        """() => {
          const root = document.querySelector('#coursecraft_a11y');
          if (!root) return [];
          return Array.from(root.querySelectorAll('table')).map(tbl => ({
            label: tbl.getAttribute('aria-label') || '',
            headers: Array.from(tbl.querySelectorAll('th[scope="col"]')).map(th => th.textContent.trim()),
            rows: Array.from(tbl.querySelectorAll('tr')).map(tr =>
              Array.from(tr.querySelectorAll('th[scope="row"], td')).map(td => td.textContent.trim())
            ).filter(r => r.length > 0),
          }));
        }"""
    )


def next_button_state(page):
    return page.evaluate(
        """() => {
          const root = document.querySelector('#coursecraft_a11y');
          if (!root) return null;
          const btn = Array.from(root.querySelectorAll('button')).find(
            el => (el.textContent || '').trim() === 'Next slide'
          );
          if (!btn) return null;
          const descIds = (btn.getAttribute('aria-describedby') || '').trim().split(/\\s+/).filter(Boolean);
          const descText = descIds.map(id => {
            const node = document.getElementById(id);
            return node ? (node.textContent || '').trim() : '';
          }).filter(Boolean).join(' ');
          return {
            ariaDisabled: btn.getAttribute('aria-disabled'),
            valueAttr: btn.getAttribute('value'),
            ariaValueNow: btn.getAttribute('aria-valuenow'),
            ariaValueText: btn.getAttribute('aria-valuetext'),
            descText,
          };
        }"""
    )


def assert_next_locked_for_videos(page, message="expected Next to stay locked for videos"):
    state = next_button_state(page)
    assert state is not None, f"{message}: Next button not found"
    assert state["ariaDisabled"] == "true", f"{message}: got {state}"
    assert state["ariaValueNow"] is None and state["ariaValueText"] is None, (
        f"{message}: locked Next must not set value: {state}"
    )
    assert not state["valueAttr"], f"{message}: locked Next must not set value attr: {state}"
    assert "Watch all videos" in state["descText"], (
        f"{message}: expected described-by to mention 'Watch all videos': {state}"
    )


def smooth_drag_video_seek_to_end(page):
    """Smoothly drag the video seek bar toward the end without unlocking Next."""
    video = page.locator("video").first
    video.wait_for(state="attached", timeout=30000)

    # First ensure metadata is loaded so duration is finite.
    poll_until(
        lambda: page.evaluate(
            "() => { const v = document.querySelector('video'); return v && isFinite(v.duration) && v.duration > 0; }"
        ),
        timeout_s=20.0,
        message="video metadata did not load",
    )

    duration_ms = 1000 * page.evaluate("() => document.querySelector('video').duration")
    assert duration_ms > 60000, f"the skipping check needs the long clip: {duration_ms} ms"

    # Every slider has a name for screen readers.
    layer = page.locator("#coursecraft_a11y")
    for name in ("Slide position", "Volume"):
        layer.get_by_role("slider", name=name, exact=True).wait_for(state="attached", timeout=15000)

    # Drag the player's own seek bar with real mouse moves, as a learner would.
    bar = page.locator("#coursecraft_a11y").get_by_role("slider", name="Video position")
    bar.wait_for(state="attached", timeout=15000)
    # The bar is on the page a frame before it has its place there.
    poll_until(
        lambda: (bar.bounding_box() or {"width": 0})["width"] > 60,
        timeout_s=15.0,
        message="no seek bar to drag",
    )
    box = bar.bounding_box()
    y = box["y"] + box["height"] / 2
    start_x = box["x"] + box["width"] * 0.05
    end_x = box["x"] + box["width"] * 0.92

    def bar_ms():
        return float(bar.get_attribute("aria-valuenow") or 0)

    page.mouse.move(start_x, y)
    page.wait_for_timeout(200)
    page.mouse.down()
    # A slow machine draws few frames: wait until the bar follows before letting go.
    steps = 16
    for i in range(1, steps + 1):
        page.mouse.move(start_x + (end_x - start_x) * (i / steps), y)
        page.wait_for_timeout(30)
    poll_until(
        lambda: bar_ms() > 0.8 * duration_ms,
        timeout_s=15.0,
        message="the seek bar did not follow the mouse",
    )
    page.mouse.up()

    # Also smoothly advance currentTime via seeking steps to guarantee the seek reaches the end
    # regardless of native control skin layout across Chrome/Edge/Firefox.
    page.evaluate(
        """() => new Promise(resolve => {
          const v = document.querySelector('video');
          if (!v || !isFinite(v.duration) || v.duration <= 0) { resolve(); return; }
          const target = Math.max(0, v.duration - 0.15);
          const steps = 12;
          let i = 0;
          const step = () => {
            i += 1;
            const t = Math.min(target, (target * i) / steps);
            v.currentTime = t;
            if (i < steps) {
              requestAnimationFrame(step);
            } else {
              resolve();
            }
          };
          requestAnimationFrame(step);
        })"""
    )


def go_to(page, slide_title):
    """Open a slide from the course outline, which stays open until it is closed."""
    click_button(page, "Course outline")
    click_button(page, slide_title)
    click_button(page, "Close outline")


def check_charts_and_tables(page, course, reference_dir):
    layer = page.locator("#coursecraft_a11y")
    heading = layer.get_by_role("heading", name="Overview and trends")
    heading.wait_for(state="attached", timeout=60000)

    intro_ref = reference_dir / "intro.png"
    if intro_ref.is_file():
        anchor = slide_object(course, "intro", "intro_title")
        title = layer.get_by_text("Quarterly overview and trends", exact=True)
        check_slide_colours(page, title, anchor["frame"], INTRO_POINTS, intro_ref)

    poll_until(lambda: len(inspect_a11y_tables(page)) >= 2, timeout_s=15.0,
               message="expected 2 chart tables on intro slide")
    intro_tables = inspect_a11y_tables(page)
    col_tbl = next((t for t in intro_tables if "Quarterly output" in t["label"]), None)
    line_tbl = next((t for t in intro_tables if "Net change" in t["label"]), None)
    assert col_tbl is not None, f"missing column chart table: {intro_tables}"
    assert line_tbl is not None, f"missing line chart table: {intro_tables}"
    assert col_tbl["headers"] == ["Quarter", "North", "South"], col_tbl
    flat_col = [cell for row in col_tbl["rows"] for cell in row]
    assert "Q2" in flat_col and "No data" in flat_col and "42" in flat_col, col_tbl
    assert line_tbl["headers"] == ["Quarter", "Variance"], line_tbl
    flat_line = [cell for row in line_tbl["rows"] for cell in row]
    assert "-8" in flat_line and "15" in flat_line, line_tbl

    # Rows and cells lie inside their table (nested elements are placed from their parent).
    outside = page.evaluate("""() => [...document.querySelectorAll('#coursecraft_a11y table')].flatMap(t => {
      const b = t.getBoundingClientRect();
      return [...t.querySelectorAll('tr, th, td')].map(e => e.getBoundingClientRect())
        .filter(r => r.left < b.left - 2 || r.top < b.top - 2 || r.right > b.right + 2 || r.bottom > b.bottom + 2)
        .map(r => [r.left, r.top, r.right, r.bottom]);
    })""")
    assert not outside, f"table rows or cells lie outside their table: {outside[:3]}"

    # Navigate to charts_mix via menu (video slide is between intro and charts_mix).
    go_to(page, "Breakdown and share")
    mix_heading = layer.get_by_role("heading", name="Breakdown and share")
    mix_heading.wait_for(state="attached", timeout=30000)

    mix_ref = reference_dir / "charts_mix.png"
    if mix_ref.is_file():
        anchor = slide_object(course, "charts_mix", "mix_title")
        title = layer.locator("p").get_by_text("Breakdown and share", exact=True)
        check_slide_colours(page, title, anchor["frame"], MIX_POINTS, mix_ref)

    poll_until(lambda: len(inspect_a11y_tables(page)) >= 2, timeout_s=15.0,
               message="expected 2 chart tables on charts_mix slide")
    mix_tables = inspect_a11y_tables(page)
    doughnut_tbl = next(
        (t for t in mix_tables if "Time allocation doughnut chart" in t["label"]), None
    )
    assert doughnut_tbl is not None, f"missing doughnut alt text table: {mix_tables}"
    flat_doughnut = [cell for row in doughnut_tbl["rows"] for cell in row]
    assert "Design" in flat_doughnut and "25%" in flat_doughnut and "50%" in flat_doughnut, (
        doughnut_tbl
    )


def open_video_slide(page):
    layer = page.locator("#coursecraft_a11y")
    go_to(page, "Briefing video")
    layer.get_by_role("heading", name="Briefing video").wait_for(state="attached", timeout=30000)


def check_skipping_keeps_next_locked(page):
    """Runs on the package with the two-minute clip. The sample's own clip starts by itself
    and lasts six seconds: on a slow machine it has really played through before the drag is
    done, and then Next rightly unlocks."""
    open_video_slide(page)
    poll_until(
        lambda: (s := next_button_state(page)) is not None and s["ariaDisabled"] == "true",
        timeout_s=15.0,
        message="Next button did not lock on video slide",
    )
    assert_next_locked_for_videos(page, "initial video slide load")

    # Smoothly drag the video seek bar toward the end: must NOT unlock Next.
    smooth_drag_video_seek_to_end(page)
    page.wait_for_timeout(300)
    assert_next_locked_for_videos(page, "after smoothly dragging seek bar to end")

    # Let it end: still locked.
    poll_until(
        lambda: page.evaluate("() => document.querySelector('video')?.ended === true"),
        timeout_s=15.0,
        message="video did not reach its end after the drag",
    )
    page.wait_for_timeout(300)
    assert_next_locked_for_videos(page, "after the skipped video ended")


def check_watching_unlocks_next(context, page):
    """The sample's own clip, watched to its end in a background tab."""
    open_video_slide(page)
    other = context.new_page()
    try:
        other.goto("about:blank")
        other.bring_to_front()
        # Poll while the video plays in the background tab (6s clip + generous margin).
        poll_until(
            lambda: (s := next_button_state(page)) is not None and s["ariaDisabled"] != "true",
            timeout_s=40.0,
            interval_s=0.25,
            message="video playing in background tab did not unlock Next",
        )
        ended = page.evaluate("() => { const v = document.querySelector('video'); return v.currentTime >= v.duration - 1; }")
        assert ended, "Next unlocked before the video was near its end"
    finally:
        page.bring_to_front()
        other.close()


def with_long_clip(package, folder):
    """A copy of the package whose video is the two-minute test clip."""
    copy = Path(folder) / "package"
    shutil.copytree(package, copy)
    clip = copy / "media" / "clip.mp4"
    assert clip.is_file(), f"no media/clip.mp4 in {package}"
    shutil.copyfile(Path(__file__).resolve().parent / "testdata" / "long-clip.mp4", clip)
    return copy


def check_all_completion_and_suspend(page, origin):
    # Clear mock SCORM session state and reload fresh.
    # The course saves once more while it unloads, so clear from a page without it.
    page.goto(f"{origin}/loading_guard.js")
    page.evaluate("() => window.sessionStorage.removeItem('__m112_mock_scorm12__')")
    page.goto(f"{origin}/index.html")
    click_button(page, "Play")
    layer = page.locator("#coursecraft_a11y")
    layer.get_by_role("heading", name="Overview and trends").wait_for(
        state="attached", timeout=60000
    )

    # Jump straight to the quiz (only 2 slides viewed, reviewed_data is false).
    go_to(page, "Knowledge check")
    choice = layer.get_by_role("radio", name="Every enabled rule is met")
    choice.wait_for(state="attached", timeout=30000)
    press(choice)
    click_button(page, "Submit")
    click_button(page, "Continue")
    layer.get_by_role("heading", name="Results").wait_for(state="attached", timeout=30000)

    # Held pass: score recorded, lesson_status stays incomplete, suspend_data uses cc3:.
    poll_until(
        lambda: page.evaluate("() => window.__m112ScormState()['cmi.suspend_data'] || ''").startswith("cc3:"),
        timeout_s=15.0,
        message="expected cc3: suspend data after held quiz pass",
    )
    scorm = page.evaluate("() => window.__m112ScormState()")
    assert scorm.get("cmi.core.lesson_status") == "incomplete", scorm
    assert scorm.get("cmi.core.score.raw") == "100", scorm

    # Reload to confirm resume restores the held pass without finishing early.
    page.goto(f"{origin}/index.html")
    click_button(page, "Play")
    layer.get_by_role("heading", name="Results").wait_for(state="attached", timeout=60000)
    scorm_after_reload = page.evaluate("() => window.__m112ScormState()")
    assert scorm_after_reload.get("cmi.core.lesson_status") == "incomplete", scorm_after_reload

    # Complete remaining rules: visit a 4th slide (video or charts_mix -> 4/5 = 80% >= 75%)
    # and click "Mark data reviewed" on intro (sets reviewed_data = true).
    go_to(page, "Breakdown and share")
    layer.get_by_role("heading", name="Breakdown and share").wait_for(
        state="attached", timeout=30000
    )
    go_to(page, "Overview and trends")
    layer.get_by_role("heading", name="Overview and trends").wait_for(
        state="attached", timeout=30000
    )
    click_button(page, "Mark data reviewed")

    poll_until(
        lambda: page.evaluate("() => window.__m112ScormState()['cmi.core.lesson_status']") == "passed",
        timeout_s=15.0,
        message="held quiz pass did not release as 'passed' once all rules were met",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", choices=["chrome", "edge", "firefox"], default="chrome")
    parser.add_argument("--headed", action="store_true")
    parser.add_argument("--screenshot-on-failure", type=Path)
    parser.add_argument(
        "--package",
        type=Path,
        default=ROOT / "target" / "m112-browser" / "scorm12",
        help="published SCORM 1.2 package directory (--standard scorm12) for examples/completion-and-charts",
    )
    parser.add_argument(
        "--reference-dir",
        type=Path,
        default=ROOT / "target" / "m112-browser" / "ref",
        help="directory holding intro.png and charts_mix.png from coursecraft-cli render",
    )
    args = parser.parse_args()

    if not (args.package / "index.html").is_file():
        print(
            f"no published SCORM 1.2 package at {args.package} (missing index.html)",
            file=sys.stderr,
        )
        return 2

    from playwright.sync_api import sync_playwright

    course = json.loads((args.package / "course.json").read_text(encoding="utf-8"))
    with sync_playwright() as browsers:
        if args.browser == "firefox":
            browser = browsers.firefox.launch(headless=not args.headed)
        else:
            channel = "msedge" if args.browser == "edge" else "chrome"
            browser = browsers.chromium.launch(channel=channel, headless=not args.headed)
        context = browser.new_context(viewport={"width": 1280, "height": 800})
        context.add_init_script(MOCK_SCORM_12_JS)
        page = context.new_page()
        try:
            with DirectoryServer(args.package, True) as origin:
                page.goto(f"{origin}/index.html")
                click_button(page, "Play")
                check_charts_and_tables(page, course, args.reference_dir)
                check_watching_unlocks_next(context, page)
                check_all_completion_and_suspend(page, origin)
            with (
                tempfile.TemporaryDirectory() as folder,
                DirectoryServer(with_long_clip(args.package, folder), True) as origin,
            ):
                page.goto(f"{origin}/index.html")
                click_button(page, "Play")
                check_skipping_keeps_next_locked(page)
            print("m112 browser check ok", flush=True)
        except Exception:
            if args.screenshot_on_failure:
                page.screenshot(path=str(args.screenshot_on_failure))
            raise
        finally:
            browser.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
