//! Tests of the chart geometry. Text is measured as half its size per letter.

use coursecraft_course::{Chart, ChartLabels, ChartLegend, ChartSeries, ChartType, TextStyle};
use egui::{Rect, Vec2, pos2, vec2};

use super::*;

fn measure(text: &str, size: f32, _bold: bool) -> Vec2 {
    #[allow(clippy::cast_precision_loss)]
    let letters = text.chars().count() as f32;
    vec2(letters * size * 0.5, size * 1.2)
}

fn frame() -> Rect {
    Rect::from_min_size(pos2(100.0, 50.0), vec2(600.0, 400.0))
}

fn chart(kind: ChartType, rows: &[&[Option<f64>]]) -> Chart {
    let categories = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    Chart {
        chart: kind,
        categories: (0..categories).map(|i| format!("C{i}")).collect(),
        series: rows
            .iter()
            .enumerate()
            .map(|(i, row)| ChartSeries {
                name: format!("S{i}"),
                values: row.to_vec(),
                color: None,
            })
            .collect(),
        style: TextStyle {
            size: 16.0,
            ..TextStyle::default()
        },
        ..Chart::default()
    }
}

fn place(chart: &Chart) -> ChartLayout {
    layout_chart(chart, frame(), 1.0, false, &measure)
}

fn assert_inside(layout: &ChartLayout, outer: Rect) {
    let outer = outer.expand(0.5);
    for text in &layout.texts {
        assert!(outer.contains_rect(text.rect), "{text:?} leaves {outer:?}");
    }
    for bar in &layout.bars {
        assert!(outer.contains_rect(bar.rect), "{bar:?} leaves {outer:?}");
    }
    for point in layout.runs.iter().flat_map(|run| &run.points) {
        assert!(outer.contains(*point), "{point:?} leaves {outer:?}");
    }
    for key in &layout.keys {
        assert!(outer.contains_rect(key.rect), "{key:?} leaves {outer:?}");
    }
}

#[test]
fn axis_steps_are_round_and_cover_the_values() {
    for (low, high, most) in [
        (0.0, 97.0, 5),
        (-3.0, 12.0, 6),
        (0.0, 0.000_37, 4),
        (-1e15, 1e15, 6),
        (12.0, 12.0, 5),
        (0.0, 0.0, 5),
        (f64::NAN, f64::INFINITY, 5),
    ] {
        let scale = value_scale(low, high, true, most);
        let ticks = scale.ticks();
        assert!(scale.step > 0.0 && scale.step.is_finite(), "{scale:?}");
        assert!((2..=9).contains(&ticks.len()), "{low}..{high}: {ticks:?}");
        assert!(ticks.contains(&0.0), "{ticks:?}");
        if low.is_finite() && high.is_finite() {
            assert!(scale.min <= low && scale.max >= high, "{scale:?}");
        }
        let lead = scale.step / 10f64.powf(scale.step.log10().floor());
        assert!(
            [1.0, 2.0, 2.5, 5.0, 10.0]
                .iter()
                .any(|n| (lead - n).abs() < 1e-6),
            "step {}",
            scale.step
        );
    }
    assert_eq!(value_scale(0.0, 100.0, true, 5).ticks().len(), 6);
    assert_eq!(value_scale(0.0, 1.0, true, 4).decimals, 2, "0.25");
    assert_eq!(value_scale(0.0, 10.0, true, 4).decimals, 1, "2.5");
}

#[test]
fn bars_start_at_zero_and_close_lines_do_not() {
    let rows: &[&[Option<f64>]] = &[&[Some(1000.0), Some(1010.0)]];
    assert!(chart_scale(&chart(ChartType::Column, rows), 5).min <= 0.0);
    assert!(chart_scale(&chart(ChartType::Line, rows), 5).min >= 990.0);
    let wide: &[&[Option<f64>]] = &[&[Some(10.0), Some(100.0)]];
    assert!(chart_scale(&chart(ChartType::Line, wide), 5).min <= 0.0);
}

#[test]
fn columns_grow_with_their_value_and_hang_below_zero() {
    let layout = place(&chart(
        ChartType::Column,
        &[&[Some(10.0), Some(20.0), Some(-5.0), None, Some(0.0)]],
    ));
    assert_inside(&layout, frame());
    assert_eq!(layout.bars.len(), 4, "a gap draws no bar");
    let base = layout
        .rules
        .iter()
        .find(|rule| rule.baseline)
        .expect("baseline")
        .from
        .y;
    let [ten, twenty, minus, zero] = [0, 1, 2, 3].map(|i| layout.bars[i].rect);
    assert!((ten.bottom() - base).abs() < 0.01);
    assert!((twenty.height() - ten.height() * 2.0).abs() < 0.1);
    assert!((minus.top() - base).abs() < 0.01 && minus.height() > 1.0);
    assert!(zero.height() < 0.01);
    assert!(ten.right() < twenty.left());
}

#[test]
fn bars_run_right_with_the_first_category_on_top() {
    let layout = place(&chart(
        ChartType::Bar,
        &[&[Some(10.0), Some(20.0)], &[Some(5.0), Some(-5.0)]],
    ));
    assert_inside(&layout, frame());
    assert_eq!(layout.bars.len(), 4);
    let first = layout.bars[0].rect;
    let second = layout.bars[1].rect;
    assert!((second.width() - first.width() * 2.0).abs() < 0.1);
    assert!(first.bottom() < second.top());
    let negative = layout.bars[3].rect;
    assert!((negative.right() - first.left()).abs() < 0.01);
}

#[test]
fn bars_of_one_category_do_not_overlap() {
    for count in 1..=12 {
        let mut before = 0.0;
        for series in 0..count {
            let (start, end) = bar_span(series, count, 100.0);
            assert!(start >= before && end > start && end <= 100.0);
            before = end;
        }
    }
}

#[test]
fn a_gap_breaks_a_line() {
    let layout = place(&chart(
        ChartType::Line,
        &[&[Some(1.0), Some(2.0), None, Some(f64::NAN), Some(3.0)]],
    ));
    let lengths: Vec<usize> = layout.runs.iter().map(|run| run.points.len()).collect();
    assert_eq!(lengths, [2, 1]);
    assert_inside(&layout, frame());
}

#[test]
fn slices_fill_the_pie_and_leave_out_what_is_not_above_zero() {
    let chart = chart(
        ChartType::Pie,
        &[&[Some(1.0), Some(-4.0), Some(0.0), Some(3.0)], &[Some(9.0)]],
    );
    let slices = pie_slices(&chart);
    assert_eq!(slices.len(), 2);
    assert_eq!((slices[0].category, slices[1].category), (0, 3));
    assert!(slices[0].from == 0.0 && (slices[0].to - 0.25).abs() < 1e-6);
    assert!(slices[1].from == slices[0].to && (slices[1].to - 1.0).abs() < 1e-6);
    // A quarter from the top ends at the right.
    let outline = slice_outline(&slices[0], pos2(0.0, 0.0), 10.0);
    let (start, end) = (outline[1], outline[outline.len() - 1]);
    assert!((start - pos2(0.0, -10.0)).length() < 0.01);
    assert!((end - pos2(10.0, 0.0)).length() < 0.01);

    let layout = place(&chart);
    assert_eq!(layout.keys.len(), 2, "the legend names drawn slices only");
    assert!(layout.radius > 50.0);
    assert!(frame().contains_rect(Rect::from_center_size(
        layout.center,
        Vec2::splat(layout.radius * 2.0)
    )));
    assert!(pie_slices(&self::chart(ChartType::Pie, &[&[Some(-1.0)]])).is_empty());
}

#[test]
fn the_legend_takes_its_side_and_one_series_needs_none() {
    let two: &[&[Option<f64>]] = &[&[Some(1.0)], &[Some(2.0)]];
    let mut chart = chart(ChartType::Column, two);
    let at = |chart: &Chart| {
        let layout = place(chart);
        assert_inside(&layout, frame());
        let bar = layout.bars[0].rect;
        (layout.keys.first().map(|key| key.rect), bar)
    };
    let (key, bar) = at(&chart);
    assert!(key.expect("bottom").top() > bar.bottom());
    chart.legend = ChartLegend::Top;
    let (key, bar) = at(&chart);
    assert!(key.expect("top").bottom() < bar.top());
    chart.legend = ChartLegend::Right;
    let (key, bar) = at(&chart);
    assert!(key.expect("right").left() > bar.right());
    chart.legend = ChartLegend::None;
    assert!(at(&chart).0.is_none());
    chart.legend = ChartLegend::Bottom;
    chart.series.truncate(1);
    assert!(at(&chart).0.is_none());
}

#[test]
fn value_labels_stay_inside_and_never_cover_each_other() {
    let row: Vec<Option<f64>> = (0..60).map(|i| Some(f64::from(i) * 1234.5)).collect();
    for kind in [
        ChartType::Column,
        ChartType::Bar,
        ChartType::Line,
        ChartType::Pie,
    ] {
        let mut chart = chart(kind, &[&row, &row]);
        chart.labels = ChartLabels::Value;
        chart.legend = ChartLegend::None;
        let layout = place(&chart);
        assert!(!layout.texts.is_empty());
        for (i, a) in layout.texts.iter().enumerate() {
            assert!(
                frame().expand(1.0).contains_rect(a.rect),
                "{kind:?} {a:?} leaves the frame"
            );
            for b in layout.texts.iter().skip(i + 1) {
                let common = a.rect.shrink(0.6).intersect(b.rect.shrink(0.6));
                assert!(!common.is_positive(), "{kind:?}: {a:?} covers {b:?}");
            }
        }
    }
}

#[test]
fn a_pie_label_carries_the_share_and_the_name_without_a_legend() {
    let mut chart = chart(ChartType::Pie, &[&[Some(1.0), Some(3.0)]]);
    chart.labels = ChartLabels::Percent;
    let texts =
        |chart: &Chart| -> Vec<String> { place(chart).texts.into_iter().map(|t| t.text).collect() };
    assert!(texts(&chart).contains(&"25%".to_owned()));
    chart.legend = ChartLegend::None;
    assert_eq!(texts(&chart), ["C0 25%", "C1 75%"]);
}

#[test]
fn a_pie_label_shortens_the_name_and_never_the_number() {
    let mut chart = chart(ChartType::Pie, &[&[Some(1_234_567.0), Some(2_000_000.0)]]);
    chart.legend = ChartLegend::None;
    chart.labels = ChartLabels::Value;
    for name in &mut chart.categories {
        *name = "A very long name of a slice".into();
    }
    let texts = |chart: &Chart, frame: Rect| -> Vec<String> {
        layout_chart(chart, frame, 1.0, false, &measure)
            .texts
            .into_iter()
            .map(|t| t.text)
            .collect()
    };
    let wide = texts(&chart, frame());
    assert_eq!(wide.len(), 2, "{wide:?}");
    assert!(
        wide[0].starts_with('A') && wide[0].ends_with("… 1234567"),
        "{wide:?}"
    );
    // No room for seven digits: the number goes, whole.
    let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(130.0, 400.0));
    for text in texts(&chart, narrow) {
        assert!(!text.contains(|c: char| c.is_ascii_digit()), "{text:?}");
    }
}

#[test]
fn a_long_legend_shrinks_takes_columns_and_then_counts_the_rest() {
    let slices = |count: usize| {
        let row = vec![Some(1.0); count];
        let mut chart = chart(ChartType::Pie, &[&row]);
        chart.legend = ChartLegend::Right;
        chart
    };
    let small = place(&slices(5));
    assert_eq!(small.keys.len(), 5);
    assert!(small.texts.iter().all(|t| t.font_size == 16.0));

    // Nineteen fit in one column once the text is smaller, so names keep their room.
    let nineteen = place(&slices(19));
    assert_eq!(nineteen.keys.len(), 19);
    assert!(nineteen.texts[0].font_size < 16.0);
    let left = nineteen.keys[0].rect.left();
    assert!(nineteen.keys.iter().all(|key| key.rect.left() == left));

    // Fifty fit in columns of smaller text.
    let fifty = place(&slices(50));
    assert_inside(&fifty, frame());
    assert_eq!(fifty.keys.len(), 50);
    assert!(fifty.texts[0].font_size < 16.0);
    assert!(fifty.keys[49].rect.left() > fifty.keys[0].rect.right());

    for legend in [ChartLegend::Right, ChartLegend::Bottom] {
        let mut chart = slices(100);
        chart.legend = legend;
        for name in &mut chart.categories {
            name.push_str(" with a longer name");
        }
        let layout = place(&chart);
        assert_inside(&layout, frame());
        let hidden = 100 - layout.keys.len();
        assert!(hidden > 0 && layout.keys.len() > 10, "{legend:?} {hidden}");
        let count = format!("+{hidden}");
        assert!(layout.texts.iter().any(|t| t.text == count), "{legend:?}");
    }
}

#[test]
fn long_words_wrap_then_end_in_an_ellipsis() {
    let lines = wrap_text("one two three four five", 50.0, 2, 10.0, &measure);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0], "one two");
    assert!(lines[1].ends_with('…'), "{lines:?}");
    assert!(lines.iter().all(|l| measure(l, 10.0, false).x <= 50.0));
    assert_eq!(fit_text("abc", 100.0, 10.0, false, &measure), "abc");
    assert_eq!(fit_text("abcdef", 4.0, 10.0, false, &measure), "");
    assert_eq!(
        flow_rows(&[40.0, 40.0, 90.0], 5.0, 90.0),
        [vec![0, 1], vec![2]]
    );
}

#[test]
fn hostile_data_and_frames_stay_finite() {
    let wild: &[&[Option<f64>]] = &[
        &[Some(f64::MAX), Some(f64::MIN), Some(f64::NAN)],
        &[Some(f64::INFINITY), None, Some(1e-300)],
    ];
    for kind in [
        ChartType::Column,
        ChartType::Bar,
        ChartType::Line,
        ChartType::Pie,
    ] {
        for size in [
            vec2(0.0, 0.0),
            vec2(1.0, 1.0),
            vec2(3.0, 900.0),
            vec2(900.0, 3.0),
            vec2(f32::NAN, 10.0),
            vec2(1e6, 1e6),
        ] {
            let mut chart = chart(kind, wild);
            chart.title = "A title".into();
            chart.labels = ChartLabels::Value;
            chart.style.size = f32::NAN;
            let layout = layout_chart(
                &chart,
                Rect::from_min_size(pos2(0.0, 0.0), size),
                1.0,
                true,
                &measure,
            );
            assert!(layout.texts.iter().all(|t| t.rect.is_finite()));
            assert!(layout.bars.iter().all(|b| b.rect.is_finite()));
            assert!(
                layout
                    .runs
                    .iter()
                    .flat_map(|r| &r.points)
                    .all(|p| p.is_finite())
            );
            assert!(layout.radius.is_finite() && layout.center.is_finite());
        }
        assert_eq!(
            place(&chart(kind, &[])).bars.len(),
            0,
            "no data draws no bars"
        );
    }
}
