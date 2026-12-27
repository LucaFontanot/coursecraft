"""Builds 'Completion and charts', a sample course demonstrating M112 features.

Five slides covering combined ALL completion rules (75% slides viewed, quiz result,
and a course variable condition), a video watch lock on Next, and four chart kinds
(column with a null gap, line with negative values, stacked bar, and doughnut with
custom alt text and value labels).

Run from the repository root:
    python3 examples/completion-and-charts/build.py

It uses `cargo run -p coursecraft-cli` and verifies the result with `validate`
and `a11y-check`.
"""
import json
import os
import subprocess
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def cli(*args):
    subprocess.run(
        ["cargo", "run", "--quiet", "-p", "coursecraft-cli", "--", *args],
        cwd=ROOT,
        check=True,
        stdout=subprocess.DEVNULL,
    )


steps = []


def step(command, **params):
    steps.append({"command": command, "params": params})


# Course-level settings: quiz passing threshold, variable, and ALL tracking rules.
step("course.set_quiz", passing_percent=70)
step("variable.add", name="reviewed_data", value=False)
step("course.set_player", navigation="free")
step(
    "course.set_tracking",
    mode="all",
    slides_viewed={"mode": "percent", "percent": 75},
    quiz={"slide": "results"},
    variable={
        "compare": {
            "variable": "reviewed_data",
            "op": "eq",
            "value": True,
        }
    },
)

# Slide 1: intro — Column chart (with null gap), Line chart (with negatives), and review button.
step("slide.add", id="intro", title="Overview and trends", after="slide1")
step("slide.update", slide="intro", duration_ms=10000)
step("slide.delete", slide="slide1")
step(
    "object.add",
    id="intro_title",
    slide="intro",
    name="Heading",
    kind={
        "type": "text",
        "text": "Quarterly overview and trends",
        "style": {"size": 36, "bold": True, "color": "#14213D"},
    },
    frame={"x": 60, "y": 28, "w": 1160, "h": 52},
)
step(
    "object.add",
    id="intro_body",
    slide="intro",
    name="Instructions",
    kind={
        "type": "text",
        "text": "Review both charts, then select Mark data reviewed. Completion requires all three rules: 75% of slides viewed, the quiz passed, and data marked reviewed.",
        "style": {"size": 18, "color": "#334155"},
    },
    frame={"x": 60, "y": 82, "w": 1160, "h": 44},
)
step(
    "chart.insert",
    id="col_chart",
    slide="intro",
    chart_kind="column",
    title="Quarterly output",
    categories=["Q1", "Q2", "Q3", "Q4"],
    series=[
        {"name": "North", "values": [24, None, 38, 42]},
        {"name": "South", "values": [18, 29, 31, 40]},
    ],
    category_axis_title="Quarter",
    value_axis_title="Units",
    patterns=True,
    legend="bottom",
    frame={"x": 60, "y": 140, "w": 560, "h": 420},
)
step(
    "chart.insert",
    id="line_chart",
    slide="intro",
    chart_kind="line",
    title="Net change",
    categories=["Q1", "Q2", "Q3", "Q4"],
    series=[
        {"name": "Variance", "values": [12, -8, -3, 15]},
    ],
    category_axis_title="Quarter",
    value_axis_title="Change",
    legend="bottom",
    frame={"x": 660, "y": 140, "w": 560, "h": 420},
)
step(
    "object.add",
    id="btn_reviewed",
    slide="intro",
    name="Mark data reviewed button",
    kind={"type": "button", "label": "Mark data reviewed"},
    frame={"x": 60, "y": 588, "w": 280, "h": 54},
)
step(
    "object.add",
    id="reviewed_status",
    slide="intro",
    name="Review status",
    kind={
        "type": "text",
        "text": "Data reviewed: %reviewed_data%",
        "style": {"size": 18, "color": "#334155"},
    },
    frame={"x": 368, "y": 598, "w": 420, "h": 36},
)
step(
    "trigger.add",
    slide="intro",
    trigger={
        "when": {"event": "click", "object": "btn_reviewed"},
        "action": {
            "action": "set_variable",
            "variable": "reviewed_data",
            "op": "assign",
            "value": True,
        },
    },
)

# Slide 2: video — local 6s video guarded by videos_watched.
step("slide.add", id="video", title="Briefing video", after="intro")
step("slide.update", slide="video", duration_ms=60000)
step("slide.set_player_overrides", slide="video", next_requires={"kind": "videos_watched"})
step(
    "object.add",
    id="video_title",
    slide="video",
    name="Heading",
    kind={
        "type": "text",
        "text": "Briefing video",
        "style": {"size": 36, "bold": True, "color": "#14213D"},
    },
    frame={"x": 80, "y": 32, "w": 1120, "h": 52},
)
step(
    "object.add",
    id="video_note",
    slide="video",
    name="Video instructions",
    kind={
        "type": "text",
        "text": "Watch this short video all the way through to unlock the Next button.",
        "style": {"size": 20, "color": "#334155"},
    },
    frame={"x": 80, "y": 90, "w": 1120, "h": 40},
)
step(
    "object.add",
    id="briefing_video",
    slide="video",
    name="Briefing clip",
    kind={
        "type": "video",
        "src": "clip.mp4",
        "autoplay": True,
        "controls": "always",
        "captions": "clip.vtt",
    },
    file_duration_ms=6000,
    frame={"x": 240, "y": 144, "w": 800, "h": 450},
)
step(
    "object.update",
    slide="video",
    object="briefing_video",
    description="Short test-pattern video demonstrating the video watch lock.",
)
step(
    "object.add",
    id="btn_pause_video",
    slide="video",
    name="Pause video button",
    kind={"type": "button", "label": "Pause video"},
    frame={"x": 540, "y": 612, "w": 200, "h": 48},
)
step(
    "trigger.add",
    slide="video",
    trigger={
        "when": {"event": "click", "object": "btn_pause_video"},
        "action": {"action": "pause_media", "object": "briefing_video"},
    },
)

# Slide 3: charts_mix — Stacked bar and Doughnut charts with custom alt text and show_values.
step("slide.add", id="charts_mix", title="Breakdown and share", after="video")
step("slide.update", slide="charts_mix", duration_ms=10000)
step(
    "object.add",
    id="mix_title",
    slide="charts_mix",
    name="Heading",
    kind={
        "type": "text",
        "text": "Breakdown and share",
        "style": {"size": 36, "bold": True, "color": "#14213D"},
    },
    frame={"x": 60, "y": 32, "w": 1160, "h": 52},
)
step(
    "chart.insert",
    id="stacked_bar",
    slide="charts_mix",
    chart_kind="bar_stacked",
    title="Team workload",
    categories=["Planning", "Build", "Review"],
    series=[
        {"name": "Core", "values": [14, 32, 18]},
        {"name": "Support", "values": [8, 12, 10]},
    ],
    category_axis_title="Phase",
    value_axis_title="Hours",
    show_values=True,
    legend="bottom",
    frame={"x": 60, "y": 116, "w": 560, "h": 480},
)
step(
    "chart.insert",
    id="doughnut_chart",
    slide="charts_mix",
    chart_kind="doughnut",
    title="Time allocation",
    categories=["Design", "Delivery", "Support"],
    series=[
        {"name": "Hours", "values": [25, 50, 25]},
    ],
    number_format="percent",
    show_values=True,
    legend="bottom",
    frame={"x": 660, "y": 116, "w": 560, "h": 480},
)
step(
    "object.update",
    slide="charts_mix",
    object="doughnut_chart",
    description="Time allocation doughnut chart: Design 25%, Delivery 50%, Support 25%.",
)

# Slide 4: quiz — graded multiple choice question (10 points, 1 attempt).
step("slide.add", id="quiz", title="Knowledge check", after="charts_mix")
step("slide.update", slide="quiz", duration_ms=10000)
step(
    "question.insert",
    slide="quiz",
    kind="multiple_choice",
    prompt="Which condition completes a course set to require all rules?",
    correct_feedback="Correct. Every enabled rule must be met.",
    incorrect_feedback="Not quite. All enabled rules must be met before completion.",
)
step(
    "question.set",
    slide="quiz",
    question={
        "kind": "multiple_choice",
        "prompt": "Which condition completes a course set to require all rules?",
        "choices": [
            {"id": "a", "text": "Every enabled rule is met", "correct": True},
            {"id": "b", "text": "Any single rule is met", "correct": False},
            {"id": "c", "text": "Only the quiz is opened", "correct": False},
        ],
        "points": 10,
        "attempts": 1,
        "correct_layer": "Correct1",
        "incorrect_layer": "Incorrect1",
    },
)

# Slide 5: results — submits quiz results on entry and provides a Retry button.
step("slide.add", id="results", title="Results", after="quiz")
step("slide.update", slide="results", duration_ms=10000)
step(
    "object.add",
    id="results_title",
    slide="results",
    name="Heading",
    kind={
        "type": "text",
        "text": "Course results",
        "style": {"size": 36, "bold": True, "color": "#14213D"},
    },
    frame={"x": 80, "y": 80, "w": 1120, "h": 56},
)
step(
    "object.add",
    id="results_score",
    slide="results",
    name="Score summary",
    kind={
        "type": "text",
        "text": "Quiz score: %Course.ScorePercent%%",
        "style": {"size": 28, "bold": True, "color": "#14213D"},
    },
    frame={"x": 80, "y": 172, "w": 1120, "h": 50},
)
step(
    "object.add",
    id="results_note",
    slide="results",
    name="Completion note",
    kind={
        "type": "text",
        "text": "Passing score: 70%. When all rules are required, your final status is held until every enabled rule is met.",
        "style": {"size": 20, "color": "#334155"},
    },
    frame={"x": 80, "y": 244, "w": 1120, "h": 64},
)
step(
    "object.add",
    id="btn_retry",
    slide="results",
    name="Retry quiz button",
    kind={"type": "button", "label": "Retry quiz"},
    frame={"x": 80, "y": 360, "w": 220, "h": 54},
)
step(
    "trigger.add",
    slide="results",
    trigger={
        "when": {"event": "timeline_starts"},
        "action": {"action": "submit_results"},
    },
)
step(
    "trigger.add",
    slide="results",
    trigger={
        "when": {"event": "click", "object": "btn_retry"},
        "action": {"action": "retry_quiz"},
    },
)
step(
    "trigger.add",
    slide="results",
    trigger={
        "when": {"event": "click", "object": "btn_retry"},
        "action": {"action": "jump_to_slide", "target": {"id": "quiz"}},
    },
)

with tempfile.TemporaryDirectory() as work:
    blank = os.path.join(work, "blank.json")
    script = os.path.join(work, "script.json")
    with open(script, "w", encoding="utf-8") as f:
        json.dump(steps, f)
    cli("new", blank, "--title", "Completion and Charts")
    with open(blank, "r", encoding="utf-8") as f:
        data = json.load(f)
    data["id"] = "completion-and-charts"
    with open(blank, "w", encoding="utf-8") as f:
        json.dump(data, f)
    cli("run", blank, script, "-o", os.path.join(HERE, "course.json"))

course = os.path.join(HERE, "course.json")
cli("validate", course)
cli("a11y-check", course)
print("wrote", course)
