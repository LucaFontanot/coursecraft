# Completion and charts

A five-slide sample course showing combined ALL completion rules, a video watch lock on Next, and
four editable chart kinds.

| Slide | Id | What it shows |
|---|---|---|
| Overview and trends | `intro` | Column chart (with a `null` gap and patterns), line chart (with negative values), and a **Mark data reviewed** button setting `reviewed_data = true` |
| Briefing video | `video` | A 6-second local video (`media/clip.mp4`) with `next_requires: videos_watched` |
| Breakdown and share | `charts_mix` | Stacked bar chart and doughnut chart with custom alt text (`description`) and value labels |
| Knowledge check | `quiz` | Graded multiple-choice question (10 points, 70% passing score) |
| Results | `results` | Submits quiz results on entry and offers a **Retry quiz** button |

## Tracking rules

`tracking.mode` is `all` with three enabled rules:

1. **Slides viewed:** `75%` of the 5 slides (`ceil(5 × 0.75) = 4` distinct slides).
2. **Quiz result:** `results` slide.
3. **Variable:** `reviewed_data == true`.

Because every rule is required, submitting the quiz before the other rules are met holds the quiz
outcome and emits `Score(Incomplete)` with no completion status. Once the remaining rules are met,
the held outcome releases (`Passed`, or `Failed` if the quiz was failed).

## Media

`media/clip.mp4` (6 s, 320×180, H.264/AAC, ~90 KB) was generated locally with `ffmpeg` using its
built-in test pattern and a 440 Hz tone:

```sh
ffmpeg -y -f lavfi -i testsrc2=size=320x180:rate=15:duration=6 \
  -f lavfi -i sine=frequency=440:sample_rate=22050:duration=6 \
  -c:v libx264 -pix_fmt yuv420p -crf 36 -preset veryfast -g 15 \
  -c:a aac -b:a 24k -ac 1 -shortest -movflags +faststart media/clip.mp4
```

## Build and check

```sh
python3 examples/completion-and-charts/build.py
cargo run -p coursecraft-cli -- validate examples/completion-and-charts/course.json
cargo run -p coursecraft-cli -- simulate examples/completion-and-charts/course.json examples/completion-and-charts/pass.inputs.json
cargo run -p coursecraft-cli -- simulate examples/completion-and-charts/course.json examples/completion-and-charts/fail.inputs.json
cargo run -p coursecraft-cli -- publish examples/completion-and-charts/course.json --standard scorm12 -o out-scorm12.zip
cargo run -p coursecraft-cli -- render examples/completion-and-charts/course.json --slide intro --mode player --width 1280 -o intro.png
```
