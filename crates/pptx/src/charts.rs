//! Office charts: the numbers a presentation stores beside each chart, read as a
//! chart object. The embedded workbook is never opened.

use coursecraft_course::{
    CHART_MAX_AFFIX_CHARS, CHART_MAX_AXIS_BOUND, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES,
    CHART_MAX_SERIES, ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries,
    ChartSliceLabels, Color, MAX_TEXT_SIZE, Object, ObjectKind, Rect, Timing,
};

use crate::SkipKind;
use crate::SlideContext;
use crate::archive::is_safe_relative_path;
use crate::master_layout::{GroupTransform, clamp_object_frame};
use crate::shapes::{normalized_pptx_rotation, xfrm_rotation};
use crate::theme::{ThemePalette, resolve_solid_fill};
use crate::xml_tree::{XmlNode, attr_flag, parse_emu, parse_emu_offset, parse_xml_tree};

/// Kinds of chart with no counterpart, and their names in the report.
const UNSUPPORTED_CHART_ELEMENTS: &[(&str, &str)] = &[
    ("scatterChart", "scatter chart"),
    ("bubbleChart", "bubble chart"),
    ("radarChart", "radar chart"),
    ("surfaceChart", "surface chart"),
    ("surface3DChart", "3D surface chart"),
    ("stockChart", "stock chart"),
];

/// What a chart lost on its way in, each thing once.
#[derive(Default)]
struct Losses(Vec<String>);

impl Losses {
    fn note(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.0.contains(&text) {
            self.0.push(text);
        }
    }
}

/// Import one `p:graphicFrame` holding a `<c:chart>` element by reading the cached
/// values of its chart part. A chart that cannot be read is reported and left out;
/// one that loses part of its look or data is reported too.
pub(crate) fn process_chart(
    frame_node: &XmlNode,
    chart_el: &XmlNode,
    transform: GroupTransform,
    cx: &mut SlideContext<'_, '_>,
) {
    let props = frame_node
        .child("nvGraphicFramePr")
        .and_then(|nv| nv.child("cNvPr"));
    let name = props
        .and_then(|props| props.attr("name"))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(
            || format!("Chart {}", cx.tracker.chart_count.saturating_add(1)),
            str::to_owned,
        );

    let mut losses = Losses::default();
    let read = load_chart_root(chart_el, cx)
        .and_then(|root| Ok((frame_rect(frame_node, transform, cx)?, root)))
        .and_then(|(frame, root)| {
            let kind = chart_from_part(&root, cx.theme, cx.layout.font_scale(), &mut losses)?;
            Ok((frame, kind))
        });
    let (frame, kind) = match read {
        Ok(read) => read,
        Err(reason) => {
            cx.tracker
                .report_chart(SkipKind::Chart, format!("Chart '{name}' skipped: {reason}"));
            return;
        }
    };
    if !losses.0.is_empty() {
        cx.tracker.report_chart(
            SkipKind::SimplifiedChart,
            format!("Chart '{name}' simplified: {}", losses.0.join("; ")),
        );
    }

    cx.tracker.chart_count = cx.tracker.chart_count.saturating_add(1);
    let own_rotation = xfrm_rotation(frame_node.child("xfrm"));
    let frame = clamp_object_frame(frame, cx.tracker);
    cx.objects.push(Object {
        backdrop: None,
        former_group: None,
        place: None,
        phone: None,
        button_set: None,
        id: format!("chart{}", cx.tracker.chart_count),
        name,
        kind,
        frame,
        timing: Timing::default(),
        states: Vec::new(),
        initial_state: "normal".to_string(),
        state_transition_ms: 0,
        entrance: None,
        exit: None,
        motion_paths: Vec::new(),
        emphasis: Vec::new(),
        focus_order: None,
        decorative: false,
        description: props
            .and_then(|props| props.attr("descr"))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        group: None,
        panel: None,
        rotation: normalized_pptx_rotation(transform.rotation + own_rotation),
        // A chart is never mirrored: its words and numbers would not read.
        flip_h: false,
        flip_v: false,
        opacity: 1.0,
        shadow: None,
        glow: None,
        drag: None,
        locked: false,
        editor_hidden: false,
        placeholder: None,
        stretch: false,
    });
}

fn frame_rect(
    frame_node: &XmlNode,
    transform: GroupTransform,
    cx: &SlideContext<'_, '_>,
) -> Result<Rect, String> {
    let xfrm = frame_node.child("xfrm").ok_or("missing chart position")?;
    let number = |node: &str, key: &str, parse: fn(&str) -> Option<f64>| {
        xfrm.child(node)
            .and_then(|node| node.attr(key))
            .and_then(parse)
            .ok_or("invalid chart position or size")
    };
    let (x, y, w, h) = transform.apply(
        number("off", "x", parse_emu_offset)?,
        number("off", "y", parse_emu_offset)?,
        number("ext", "cx", parse_emu)?,
        number("ext", "cy", parse_emu)?,
    );
    Ok(cx.layout.to_slide_px(x, y, w, h))
}

/// Read the chart part, never following an external or unsafe path.
fn load_chart_root(chart_el: &XmlNode, cx: &SlideContext<'_, '_>) -> Result<XmlNode, String> {
    const UNREADABLE: &str = "unreadable chart data";
    let rel = chart_el
        .attr("r:id")
        .or_else(|| chart_el.attr("id"))
        .and_then(|id| cx.slide_rels.get(id))
        .ok_or(UNREADABLE)?;
    if rel.is_external {
        return Err("external chart target".to_owned());
    }
    let target = rel.target.as_deref().ok_or(UNREADABLE)?;
    if !is_safe_relative_path(target) {
        return Err("unsafe chart target".to_owned());
    }
    let bytes = cx
        .entries
        .get_checked(target)
        .ok()
        .flatten()
        .ok_or(UNREADABLE)?;
    let xml = std::str::from_utf8(&bytes).map_err(|_| UNREADABLE)?;
    Ok(parse_xml_tree(xml, target, cx.limits.max_xml_depth).map_err(|_| UNREADABLE)?)
}

/// One group of series drawn the same way, as `c:barChart`.
struct Plot<'a> {
    node: &'a XmlNode,
    kind: ChartKind,
    /// `percentStacked`: the source axis normalizes values to 0..100%, while CourseCraft plots
    /// the raw series values directly.
    percent_stacked: bool,
}

/// The CourseCraft type for one plot group and whether it was `percentStacked`; `None` for the
/// kinds with no counterpart.
fn plot_kind(node: &XmlNode, losses: &mut Losses) -> Option<(ChartKind, bool)> {
    let grouping = node.child("grouping").and_then(|g| g.attr("val"));
    let percent_stacked = grouping == Some("percentStacked");
    let stacked = matches!(grouping, Some("stacked" | "percentStacked"));
    let kind = match node.name.as_str() {
        "barChart" | "bar3DChart" => {
            if percent_stacked {
                losses.note("bars stacked to 100% are stacked at their own size");
            }
            let lying = node.child("barDir").and_then(|dir| dir.attr("val")) == Some("bar");
            match (lying, stacked) {
                (false, false) => ChartKind::Column,
                (false, true) => ChartKind::ColumnStacked,
                (true, false) => ChartKind::Bar,
                (true, true) => ChartKind::BarStacked,
            }
        }
        "lineChart" | "line3DChart" | "areaChart" | "area3DChart" => {
            if node.name.starts_with("area") {
                losses.note("areas are drawn as lines");
            }
            if stacked {
                losses.note("stacked lines each show their own values");
            }
            ChartKind::Line
        }
        "pieChart" | "pie3DChart" => ChartKind::Pie,
        "ofPieChart" => {
            losses.note("the second pie is joined to the first");
            ChartKind::Pie
        }
        "doughnutChart" => ChartKind::Doughnut,
        _ => return None,
    };
    if node.name.contains("3D") {
        losses.note("3-D is drawn flat");
    }
    Some((kind, percent_stacked))
}

/// The plot groups of a chart, and the one type they are all drawn as.
fn read_plots<'a>(
    plot_area: &'a XmlNode,
    losses: &mut Losses,
) -> Result<(Vec<Plot<'a>>, ChartKind), String> {
    let mut plots: Vec<Plot<'a>> = Vec::new();
    let mut unsupported: Vec<&str> = Vec::new();
    let groups = plot_area
        .children
        .iter()
        .filter(|node| node.name.ends_with("Chart"));
    for node in groups {
        match plot_kind(node, losses) {
            Some((kind, percent_stacked)) => plots.push(Plot {
                node,
                kind,
                percent_stacked,
            }),
            None => unsupported.push(
                UNSUPPORTED_CHART_ELEMENTS
                    .iter()
                    .find(|(tag, _)| *tag == node.name)
                    .map_or("unsupported chart type", |(_, label)| *label),
            ),
        }
    }
    let Some(first) = plots.first() else {
        return Err(unsupported
            .first()
            .copied()
            .unwrap_or("unsupported chart type")
            .to_owned());
    };
    if !unsupported.is_empty() {
        losses.note(format!(
            "a part with no counterpart is left out ({})",
            unsupported.join(", ")
        ));
    }
    let mut kind = first.kind;
    if plots.len() > 1 {
        // Series of another group must not be added to a stack they are not part of.
        if plots
            .iter()
            .any(|plot| matches!(plot.kind, ChartKind::ColumnStacked | ChartKind::BarStacked))
        {
            losses.note("stacked values are drawn side by side");
        }
        if plots.iter().any(|plot| plot.kind != kind) {
            losses.note("combined types are drawn as one");
        }
        kind = match kind {
            ChartKind::ColumnStacked => ChartKind::Column,
            ChartKind::BarStacked => ChartKind::Bar,
            other => other,
        };
    }
    Ok((plots, kind))
}

/// The value axis a plot group is measured on.
fn value_axis<'a>(plot_area: &'a XmlNode, plot: &XmlNode) -> Option<&'a XmlNode> {
    plot_area
        .children_named("valAx")
        .find(|axis| {
            axis.child("axId")
                .and_then(|id| id.attr("val"))
                .is_some_and(|id| {
                    plot.children_named("axId")
                        .any(|own| own.attr("val") == Some(id))
                })
        })
        .or_else(|| plot_area.child("valAx"))
}

/// The number format of an axis, and whether it is the axis's own rather than the
/// one of the data.
fn axis_format(axis: Option<&XmlNode>) -> (Option<&str>, bool) {
    let node = axis.and_then(|axis| axis.child("numFmt"));
    let own = node
        .and_then(|node| node.attr("sourceLinked"))
        .is_some_and(|linked| linked == "0" || linked == "false");
    let code = node
        .and_then(|node| node.attr("formatCode"))
        .map(str::trim)
        .filter(|code| !code.is_empty());
    (code, own)
}

/// What the axes lose.
fn note_axes(plot_area: &XmlNode, kind: ChartKind, losses: &mut Losses) {
    if plot_area.children_named("valAx").count() > 1 {
        losses.note("all series share one axis");
    }
    let scalings = || {
        plot_area
            .children_named("valAx")
            .filter_map(|axis| axis.child("scaling"))
    };
    if scalings().any(|scaling| scaling.child("logBase").is_some()) {
        losses.note("a logarithmic axis has even steps");
    }
    let lying = matches!(kind, ChartKind::Bar | ChartKind::BarStacked);
    if (!lying && category_axis_reversed(plot_area)) || scalings().any(is_reversed) {
        losses.note("a reversed axis runs the usual way");
    }
}

/// Read a chart part (`c:chartSpace`) as a chart object.
fn chart_from_part(
    root: &XmlNode,
    theme: &ThemePalette,
    font_scale: f64,
    losses: &mut Losses,
) -> Result<ObjectKind, String> {
    const UNREADABLE: &str = "unreadable chart data";
    const NO_DATA: &str = "no cached data";
    let chart_node = root
        .child("chart")
        .or_else(|| (root.name == "chart").then_some(root))
        .ok_or(UNREADABLE)?;
    let plot_area = chart_node.child("plotArea").ok_or(UNREADABLE)?;
    let (plots, kind) = read_plots(plot_area, losses)?;
    let pie_like = kind.is_pie_like();
    if !pie_like {
        note_axes(plot_area, kind, losses);
    }

    // Series in the order the author gave them, over all plot groups.
    let mut entries: Vec<(usize, usize, &XmlNode, &Plot<'_>)> = plots
        .iter()
        .flat_map(|plot| plot.node.children_named("ser").map(move |ser| (ser, plot)))
        .enumerate()
        .map(|(place, (ser, plot))| {
            let order = ser
                .child("order")
                .and_then(|order| order.attr("val"))
                .and_then(|order| order.trim().parse::<usize>().ok())
                .unwrap_or(place);
            (order, place, ser, plot)
        })
        .collect();
    entries.sort_by_key(|(order, place, ..)| (*order, *place));
    if pie_like && entries.len() > 1 {
        losses.note("only the first series is kept");
        entries.truncate(1);
    }
    if entries.len() > CHART_MAX_SERIES {
        losses.note(format!("series trimmed to {CHART_MAX_SERIES}"));
        entries.truncate(CHART_MAX_SERIES);
    }

    let date1904 = root.child("date1904").is_some_and(chart_bool_val);
    let date_axis = plot_area.child("dateAx");
    let category_axis = plot_area.child("catAx").or(date_axis);
    let (date_format, date_format_own) = axis_format(
        category_axis
            .filter(|axis| axis.child("numFmt").is_some())
            .or(date_axis),
    );
    let sers: Vec<&XmlNode> = entries.iter().map(|(_, _, ser, _)| *ser).collect();
    let (mut categories, truncated) = collect_chart_categories(
        &sers,
        date_axis.is_some(),
        date_format,
        date_format_own,
        date1904,
    )
    .ok_or(NO_DATA)?;
    if truncated {
        losses.note(format!("categories trimmed to {CHART_MAX_CATEGORIES}"));
    }

    let mut specs: Vec<ChartNumberSpec> = Vec::with_capacity(entries.len());
    let mut series: Vec<ChartSeries> = Vec::with_capacity(entries.len());
    for (index, (_, _, ser, plot)) in entries.iter().enumerate() {
        // A percentStacked value axis formats normalized 0..1 shares (e.g. "0%"); ignore it
        // because CourseCraft plots the raw series values directly.
        let (axis_code, axis_own) = if plot.percent_stacked {
            (None, false)
        } else {
            axis_format(value_axis(plot_area, plot.node))
        };
        let (mut values, cache_code) = ser.child("val").map_or_else(
            || (vec![None; categories.len()], None),
            |val| extract_chart_values(val, categories.len()),
        );
        let code = if axis_own {
            axis_code.or(cache_code.as_deref())
        } else {
            cache_code
                .as_deref()
                .filter(|code| !code.eq_ignore_ascii_case("General"))
                .or(axis_code)
        };
        let spec = code.map_or_else(ChartNumberSpec::default, parse_ooxml_num_fmt);
        for slot in &mut values {
            *slot = slot.and_then(|value| spec.shown(value));
        }
        if spec.scale_commas > 0 && values.iter().any(Option::is_some) {
            losses.note("values were scaled as shown in PowerPoint");
        }
        specs.push(spec);

        if !pie_like && ser.children_named("dPt").any(is_painted) {
            losses.note("a bar or point with its own colour takes that of its series");
        }
        if is_hidden(ser, plot.kind) {
            losses.note("a hidden series is drawn");
        }
        series.push(ChartSeries {
            name: extract_chart_series_name(ser, date1904)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("Series {}", index.saturating_add(1))),
            values,
            // The slices of a pie have the colours; its series has none to show.
            color: if pie_like {
                None
            } else {
                extract_chart_series_color(ser, plot.kind, index, theme)
            },
            point_colors: if pie_like {
                extract_chart_point_colors(ser, categories.len(), theme)
            } else {
                Vec::new()
            },
        });
    }
    if series
        .iter()
        .all(|one| one.values.iter().all(Option::is_none))
    {
        return Err(NO_DATA.to_owned());
    }

    let shared = specs.first().cloned().unwrap_or_default();
    if specs.iter().any(|spec| !spec.reads_like(&shared)) {
        losses.note("all numbers are written like those of the first series");
    }
    let (min, max) = if pie_like
        || plots.iter().any(|plot| plot.percent_stacked)
        || plot_area.children_named("valAx").count() > 1
    {
        (None, None)
    } else {
        axis_bounds(plot_area.child("valAx"), &specs)
    };

    // An Office bar chart counts its categories up from the axis at the bottom,
    // unless the axis is reversed; a CourseCraft one starts at the top.
    if matches!(kind, ChartKind::Bar | ChartKind::BarStacked) && !category_axis_reversed(plot_area)
    {
        categories.reverse();
        for one in &mut series {
            one.values.reverse();
        }
    }

    let axis_title = |axis: Option<&XmlNode>| {
        axis.filter(|_| !pie_like)
            .and_then(|axis| axis.child("title"))
            .and_then(extract_chart_title_text)
    };
    let category_axis_title = axis_title(category_axis);
    let value_axis_title = axis_title(plot_area.child("valAx"));
    let text = text_look(root, theme, font_scale);
    let shows = |what: &str| plots.iter().any(|plot| shows_label(plot.node, what));
    let (slice_labels, show_values) = match (pie_like, shows("showVal"), shows("showPercent")) {
        (false, value, _) => (None, value),
        (true, false, false) => ChartSliceLabels::None.stored(),
        (true, true, false) => ChartSliceLabels::Value.stored(),
        (true, false, true) => ChartSliceLabels::Percent.stored(),
        (true, true, true) => ChartSliceLabels::ValuePercent.stored(),
    };
    Ok(ObjectKind::Chart {
        chart_kind: kind,
        title: chart_title(chart_node, &series),
        legend: legend_position(chart_node),
        show_values,
        slice_labels,
        categories,
        series,
        category_axis_title,
        value_axis_title,
        patterns: false,
        number_format: shared.format,
        prefix: shared.prefix,
        suffix: shared.suffix,
        min,
        max,
        font: Some(text.font),
        text_size: text.size,
        bold: text.bold,
        italic: text.italic,
        text_color: text.color,
        background: None,
    })
}

/// The title's words; a title without words of its own shows the only series' name.
fn chart_title(chart_node: &XmlNode, series: &[ChartSeries]) -> Option<String> {
    let title = chart_node.child("title")?;
    if title.child("tx").is_some() {
        return extract_chart_title_text(title);
    }
    match series {
        [only] => Some(only.name.clone()),
        _ => None,
    }
}

fn legend_position(chart_node: &XmlNode) -> ChartLegendPosition {
    let Some(legend) = chart_node.child("legend") else {
        return ChartLegendPosition::None;
    };
    match legend.child("legendPos").and_then(|pos| pos.attr("val")) {
        Some("b") => ChartLegendPosition::Bottom,
        Some("t") => ChartLegendPosition::Top,
        Some("l") => ChartLegendPosition::Left,
        // `tr` is a column in the top right corner.
        _ => ChartLegendPosition::Right,
    }
}

/// Whether the plot group or one of its series writes its values.
fn shows_label(plot: &XmlNode, what: &str) -> bool {
    std::iter::once(plot)
        .chain(plot.children_named("ser"))
        .filter_map(|holder| holder.child("dLbls"))
        .any(|labels| {
            !labels.child("delete").is_some_and(chart_bool_val)
                && labels.child(what).is_some_and(chart_bool_val)
        })
}

/// The text settings of the whole chart.
struct TextLook {
    font: String,
    size: Option<f32>,
    color: Option<Color>,
    bold: bool,
    italic: bool,
}

/// The font is the deck's own when the chart names none; a size or a colour left
/// out stays automatic.
fn text_look(root: &XmlNode, theme: &ThemePalette, font_scale: f64) -> TextLook {
    let run = root
        .child("txPr")
        .and_then(|text| text.find_descendant("defRPr"));
    #[allow(clippy::cast_possible_truncation)]
    let size = run
        .and_then(|run| run.attr("sz"))
        .and_then(|size| size.trim().parse::<f64>().ok())
        .map(|size| size / 100.0 * (4.0 / 3.0) * font_scale)
        .filter(|size| size.is_finite() && *size > 0.0)
        .map(|size| size.clamp(1.0, f64::from(MAX_TEXT_SIZE)) as f32);
    TextLook {
        font: run
            .and_then(|run| run.child("latin"))
            .and_then(|latin| latin.attr("typeface"))
            .map(str::trim)
            .filter(|font| !font.is_empty())
            .unwrap_or("+mn-lt")
            .to_owned(),
        size,
        color: run.and_then(|run| resolve_solid_fill(run, theme)),
        bold: run.is_some_and(|run| attr_flag(run, "b")),
        italic: run.is_some_and(|run| attr_flag(run, "i")),
    }
}

fn category_axis_reversed(plot_area: &XmlNode) -> bool {
    ["catAx", "dateAx"]
        .iter()
        .find_map(|name| plot_area.child(name))
        .and_then(|axis| axis.child("scaling"))
        .is_some_and(is_reversed)
}

fn is_reversed(scaling: &XmlNode) -> bool {
    scaling
        .child("orientation")
        .and_then(|orientation| orientation.attr("val"))
        == Some("maxMin")
}

/// Whether the author gave one bar or point a fill or line of its own.
fn is_painted(point: &XmlNode) -> bool {
    point.child("spPr").is_some_and(|props| {
        props.child("solidFill").is_some()
            || props.child("gradFill").is_some()
            || props.child("pattFill").is_some()
            || props
                .child("ln")
                .is_some_and(|line| line.child("solidFill").is_some())
    })
}

/// Whether a series is there but not seen, as the base that lifts the bars of a
/// waterfall.
fn is_hidden(series: &XmlNode, kind: ChartKind) -> bool {
    let Some(props) = series.child("spPr") else {
        return false;
    };
    let line = props.child("ln");
    if kind == ChartKind::Line {
        let no_marker = series
            .child("marker")
            .and_then(|marker| marker.child("symbol"))
            .and_then(|symbol| symbol.attr("val"))
            == Some("none");
        return no_marker && line.is_some_and(|line| line.child("noFill").is_some());
    }
    props.child("noFill").is_some() && line.is_none_or(|line| line.child("solidFill").is_none())
}

/// How numbers are written: the shape, words before and after, and by how many
/// thousands the shown number is smaller than the stored one.
#[derive(Clone, Debug, Default, PartialEq)]
struct ChartNumberSpec {
    format: ChartNumberFormat,
    prefix: Option<String>,
    suffix: Option<String>,
    scale_commas: u32,
}

impl ChartNumberSpec {
    /// The number the chart shows for a stored one: 0.25 as 25%, 2 000 000 as 2M.
    fn shown(&self, value: f64) -> Option<f64> {
        let value = scale_down_by_thousands(value, self.scale_commas)?;
        if self.format != ChartNumberFormat::Percent {
            return Some(value);
        }
        // Moving the point in the text leaves no rounding behind.
        format!("{value}e2")
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }

    /// Whether numbers mean the same when written the other way.
    fn reads_like(&self, other: &Self) -> bool {
        (self.format == ChartNumberFormat::Percent) == (other.format == ChartNumberFormat::Percent)
            && self.prefix == other.prefix
            && self.suffix == other.suffix
            && self.scale_commas == other.scale_commas
    }
}

/// The ends of the value axis, in the numbers the chart shows. Automatic when they
/// cannot be told for all series, or make no sense.
fn axis_bounds(axis: Option<&XmlNode>, specs: &[ChartNumberSpec]) -> (Option<f64>, Option<f64>) {
    let Some(scaling) = axis.and_then(|axis| axis.child("scaling")) else {
        return (None, None);
    };
    let Some(first) = specs.first() else {
        return (None, None);
    };
    if specs.iter().any(|spec| !spec.reads_like(first)) {
        return (None, None);
    }
    let bound = |tag: &str| {
        scaling
            .child(tag)
            .and_then(|node| node.attr("val"))
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .and_then(|value| first.shown(value))
            .filter(|value| value.abs() <= CHART_MAX_AXIS_BOUND)
    };
    match (bound("min"), bound("max")) {
        (Some(low), Some(high)) if low >= high => (None, None),
        bounds => bounds,
    }
}

fn scale_down_by_thousands(value: f64, scale_commas: u32) -> Option<f64> {
    let mut scaled = value;
    for _ in 0..scale_commas.min(110) {
        scaled /= 1000.0;
    }
    scaled.is_finite().then_some(scaled)
}

fn collect_chart_categories(
    series: &[&XmlNode],
    is_date_axis: bool,
    date_ax_format_code: Option<&str>,
    date_ax_source_unlinked: bool,
    date1904: bool,
) -> Option<(Vec<String>, bool)> {
    let mut raw_categories: Option<Vec<String>> = None;
    let mut max_pt_count: usize = 0;
    for ser in series {
        if let Some(cat_node) = ser.child("cat") {
            let cats = extract_chart_categories(
                cat_node,
                is_date_axis,
                date_ax_format_code,
                date_ax_source_unlinked,
                date1904,
            );
            if !cats.is_empty() {
                max_pt_count = max_pt_count.max(cats.len());
                if raw_categories.is_none() {
                    raw_categories = Some(cats);
                }
            }
        }
        if let Some(val_node) = ser.child("val") {
            max_pt_count = max_pt_count.max(chart_val_len(val_node));
        }
    }
    let mut categories = match raw_categories {
        Some(mut cats) if !cats.is_empty() => {
            if max_pt_count > cats.len() {
                for idx in cats.len()..max_pt_count {
                    cats.push((idx.saturating_add(1)).to_string());
                }
            }
            cats
        }
        _ if max_pt_count > 0 => (1..=max_pt_count).map(|i| i.to_string()).collect(),
        _ => return None,
    };
    let truncated = categories.len() > CHART_MAX_CATEGORIES;
    categories.truncate(CHART_MAX_CATEGORIES);
    let categories = categories
        .into_iter()
        .map(|name| clean_label(&name))
        .collect();
    Some((categories, truncated))
}

fn chart_bool_val(node: &XmlNode) -> bool {
    node.attr("val")
        .is_none_or(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Text made fit for a chart label: one line, within the length limit.
fn clean_label(text: &str) -> String {
    let mut label = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.len() > CHART_MAX_LABEL_BYTES {
        let mut end = CHART_MAX_LABEL_BYTES;
        while !label.is_char_boundary(end) {
            end -= 1;
        }
        label.truncate(end);
    }
    label
}

/// A label with words in it.
fn label(text: &str) -> Option<String> {
    Some(clean_label(text)).filter(|label| !label.is_empty())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn extract_chart_title_text(title_node: &XmlNode) -> Option<String> {
    let tx = title_node.child("tx")?;
    if let Some(rich) = tx.child("rich") {
        let mut words = String::new();
        for paragraph in rich.children_named("p") {
            collect_drawing_text(paragraph, &mut words);
            words.push(' ');
        }
        return label(&words);
    }
    if let Some(cache) = tx.child("strRef").and_then(|r| r.child("strCache")) {
        return first_cache_point_text(cache);
    }
    tx.child("v").and_then(|v| label(&v.text))
}

fn collect_drawing_text(node: &XmlNode, out: &mut String) {
    if node.name == "t" {
        out.push_str(&node.text);
        return;
    }
    if node.name == "br" {
        out.push(' ');
        return;
    }
    for child in &node.children {
        collect_drawing_text(child, out);
    }
}

fn first_cache_point_text(cache: &XmlNode) -> Option<String> {
    let pt = cache
        .children_named("pt")
        .find(|p| p.attr("idx").is_none_or(|i| i.trim() == "0"))
        .or_else(|| cache.child("pt"))?;
    pt.child("v").and_then(|v| label(&v.text))
}

fn extract_chart_series_name(ser: &XmlNode, date1904: bool) -> Option<String> {
    let tx = ser.child("tx")?;
    if let Some(cache) = tx
        .child("strRef")
        .and_then(|r| r.child("strCache"))
        .or_else(|| tx.child("strLit"))
        && let Some(text) = first_cache_point_text(cache)
    {
        return Some(text);
    }
    if let Some(cache) = tx
        .child("numRef")
        .and_then(|r| r.child("numCache"))
        .or_else(|| tx.child("numLit"))
        && let Some(raw) = first_cache_point_text(cache)
    {
        let fmt_code = cache
            .child("formatCode")
            .map(|n| n.text.trim())
            .filter(|s| !s.is_empty());
        if fmt_code.is_some_and(is_ooxml_date_format)
            && let Some(formatted) = format_excel_date_serial(&raw, fmt_code, date1904)
        {
            return Some(formatted);
        }
        return Some(raw);
    }
    tx.child("v").and_then(|v| label(&v.text))
}

fn parse_chart_pt_count(cache: &XmlNode) -> usize {
    cache
        .child("ptCount")
        .and_then(|n| n.attr("val"))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0)
}

fn parse_chart_pt_idx(pt: &XmlNode) -> Option<usize> {
    pt.attr("idx")?.trim().parse::<usize>().ok()
}

fn extract_string_cache_labels(cache: &XmlNode) -> Vec<String> {
    let declared = parse_chart_pt_count(cache);
    let max_idx = cache
        .children_named("pt")
        .filter_map(parse_chart_pt_idx)
        .max()
        .map_or(0, |m| m.saturating_add(1));
    let len = declared
        .max(max_idx)
        .min(CHART_MAX_CATEGORIES.saturating_add(1));
    if len == 0 {
        return Vec::new();
    }
    let mut out = vec![String::new(); len];
    for pt in cache.children_named("pt") {
        let Some(idx) = parse_chart_pt_idx(pt) else {
            continue;
        };
        if let Some(slot) = out.get_mut(idx)
            && let Some(v) = pt.child("v")
        {
            *slot = v.text.trim().to_owned();
        }
    }
    out
}

fn extract_numeric_cache_labels(
    cache: &XmlNode,
    is_date_axis: bool,
    date_ax_format_code: Option<&str>,
    date_ax_source_unlinked: bool,
    date1904: bool,
) -> Vec<String> {
    let cache_format_code = cache
        .child("formatCode")
        .map(|n| n.text.trim())
        .filter(|s| !s.is_empty());
    let chosen_code = if date_ax_source_unlinked {
        date_ax_format_code.or(cache_format_code)
    } else {
        cache_format_code
            .filter(|c| !c.eq_ignore_ascii_case("General"))
            .or(date_ax_format_code)
    };
    let treat_as_date = is_date_axis || chosen_code.is_some_and(is_ooxml_date_format);
    let raw_labels = extract_string_cache_labels(cache);
    if !treat_as_date {
        return raw_labels;
    }
    raw_labels
        .into_iter()
        .map(|raw| format_excel_date_serial(&raw, chosen_code, date1904).unwrap_or(raw))
        .collect()
}

fn strip_ooxml_fmt_brackets(code: &str) -> String {
    let section = code.split(';').next().unwrap_or("").trim();
    let mut out = String::with_capacity(section.len());
    let mut chars = section.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '[' => {
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
            }
            '"' => {
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                }
            }
            '\\' => {
                let _ = chars.next();
            }
            '_' | '*' => {
                let _ = chars.next();
            }
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

fn strip_ooxml_fmt_brackets_keep_literals(code: &str) -> String {
    let section = code.split(';').next().unwrap_or("").trim();
    let mut out = String::with_capacity(section.len());
    let mut chars = section.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '[' => {
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
            }
            '"' => {
                out.push('"');
                for inner in chars.by_ref() {
                    out.push(inner);
                    if inner == '"' {
                        break;
                    }
                }
            }
            '\\' => {
                out.push('\\');
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
            }
            '_' | '*' => {
                let _ = chars.next();
            }
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

fn is_ooxml_date_format(code: &str) -> bool {
    let stripped = strip_ooxml_fmt_brackets(code);
    if stripped.is_empty() || stripped.eq_ignore_ascii_case("General") {
        return false;
    }
    let lower = stripped.to_ascii_lowercase();
    if lower.contains('0') || lower.contains('#') || lower.contains('?') || lower.contains('%') {
        return false;
    }
    let has_y_or_d = lower.contains('y') || lower.contains('d');
    let has_month_only = lower.contains('m') && !lower.contains('h') && !lower.contains('s');
    let has_time = lower.contains('h') && lower.contains('m');
    has_y_or_d || has_month_only || has_time
}

fn is_allowed_date_sep_str(s: &str) -> bool {
    s.chars().all(|c| matches!(c, '/' | '-' | '.' | ' ' | ','))
}

enum DateToken<'a> {
    Day { pad: bool },
    MonthNum { pad: bool },
    MonthShort,
    MonthFull,
    YearShort,
    YearFull,
    Sep(&'a str),
}

fn parse_common_date_format(code: &str) -> Option<Vec<DateToken<'_>>> {
    if code.len() > 128 {
        return None;
    }
    let bytes = code.as_bytes();
    let mut tokens = Vec::new();
    let mut has_date_tok = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        match b {
            b'/' | b'-' | b'.' | b' ' | b',' => {
                let start = i;
                i += 1;
                if let Some(sep) = code.get(start..i) {
                    tokens.push(DateToken::Sep(sep));
                }
            }
            b'\\' => {
                let rest = code.get(i + 1..)?;
                let escaped = rest.chars().next()?;
                let end = i + 1 + escaped.len_utf8();
                let sep = code.get(i + 1..end)?;
                if !is_allowed_date_sep_str(sep) {
                    return None;
                }
                tokens.push(DateToken::Sep(sep));
                i = end;
            }
            b'"' => {
                let start = i + 1;
                let rest = code.get(start..)?;
                let rel_end = rest.find('"')?;
                let inner = rest.get(..rel_end)?;
                if !is_allowed_date_sep_str(inner) {
                    return None;
                }
                if !inner.is_empty() {
                    tokens.push(DateToken::Sep(inner));
                }
                i = start + rel_end + 1;
            }
            b'd' | b'D' | b'm' | b'M' | b'y' | b'Y' => {
                let ch = b.to_ascii_lowercase();
                let start = i;
                while i < bytes.len() && bytes.get(i).is_some_and(|x| x.to_ascii_lowercase() == ch)
                {
                    i += 1;
                }
                let count = i - start;
                let tok = match (ch, count) {
                    (b'd', 1) => DateToken::Day { pad: false },
                    (b'd', 2) => DateToken::Day { pad: true },
                    (b'm', 1) => DateToken::MonthNum { pad: false },
                    (b'm', 2) => DateToken::MonthNum { pad: true },
                    (b'm', 3) => DateToken::MonthShort,
                    (b'm', 4) => DateToken::MonthFull,
                    (b'y', 2) => DateToken::YearShort,
                    (b'y', 4) => DateToken::YearFull,
                    _ => return None,
                };
                has_date_tok = true;
                tokens.push(tok);
            }
            _ => return None,
        }
    }
    has_date_tok.then_some(tokens)
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTH_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn format_excel_date_serial(
    raw: &str,
    format_code: Option<&str>,
    date1904: bool,
) -> Option<String> {
    let serial = raw.trim().parse::<f64>().ok()?;
    if !serial.is_finite() || serial < 0.0 {
        return None;
    }
    // Upper bound: year 9999-12-31 is serial 2,958,465 in 1900 system and 2,957,003 in 1904.
    let max_serial = if date1904 { 2_957_004.0 } else { 2_958_466.0 };
    if serial >= max_serial {
        return None;
    }
    let whole_days = serial.floor() as i64;
    let frac = serial - whole_days as f64;
    if whole_days == 0 && !date1904 {
        if frac > 0.0 {
            let mins = (frac * 1440.0).round() as u32;
            let hh = (mins / 60) % 24;
            let mm = mins % 60;
            return Some(format!("{hh:02}:{mm:02}"));
        }
        return None;
    }
    if whole_days == 0 && date1904 && frac > 0.0 {
        let mins = (frac * 1440.0).round() as u32;
        let hh = (mins / 60) % 24;
        let mm = mins % 60;
        return Some(format!("{hh:02}:{mm:02}"));
    }

    let (year, month, day) = if date1904 {
        civil_from_days(whole_days - 24_107)
    } else if whole_days == 60 {
        // Excel 1900 leap-year quirk: serial 60 represents 1900-02-29.
        (1900, 2, 29)
    } else if whole_days < 60 {
        civil_from_days(whole_days - 25_568)
    } else {
        civil_from_days(whole_days - 25_569)
    };
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let cleaned = format_code
        .filter(|code| code.split(';').next().unwrap_or("").len() <= 128)
        .map(strip_ooxml_fmt_brackets_keep_literals);
    if let Some(ref fmt) = cleaned
        && let Some(tokens) = parse_common_date_format(fmt)
    {
        let mut out = String::new();
        for tok in tokens {
            match tok {
                DateToken::Day { pad: false } => out.push_str(&day.to_string()),
                DateToken::Day { pad: true } => out.push_str(&format!("{day:02}")),
                DateToken::MonthNum { pad: false } => out.push_str(&month.to_string()),
                DateToken::MonthNum { pad: true } => out.push_str(&format!("{month:02}")),
                DateToken::MonthShort => {
                    if let Some(name) = MONTH_SHORT.get((month - 1) as usize) {
                        out.push_str(name);
                    }
                }
                DateToken::MonthFull => {
                    if let Some(name) = MONTH_FULL.get((month - 1) as usize) {
                        out.push_str(name);
                    }
                }
                DateToken::YearShort => out.push_str(&format!("{:02}", year.rem_euclid(100))),
                DateToken::YearFull => out.push_str(&format!("{year:04}")),
                DateToken::Sep(s) => out.push_str(s),
            }
        }
        return Some(out);
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

fn extract_chart_categories(
    cat_node: &XmlNode,
    is_date_axis: bool,
    date_ax_format_code: Option<&str>,
    date_ax_source_unlinked: bool,
    date1904: bool,
) -> Vec<String> {
    if let Some(cache) = cat_node
        .child("strRef")
        .and_then(|r| r.child("strCache"))
        .or_else(|| cat_node.child("strLit"))
    {
        return extract_string_cache_labels(cache);
    }
    if let Some(cache) = cat_node
        .child("numRef")
        .and_then(|r| r.child("numCache"))
        .or_else(|| cat_node.child("numLit"))
    {
        return extract_numeric_cache_labels(
            cache,
            is_date_axis,
            date_ax_format_code,
            date_ax_source_unlinked,
            date1904,
        );
    }
    if let Some(multi) = cat_node
        .child("multiLvlStrRef")
        .and_then(|r| r.child("multiLvlStrCache"))
    {
        let declared = parse_chart_pt_count(multi);
        let max_idx = multi
            .children_named("lvl")
            .flat_map(|lvl| lvl.children_named("pt"))
            .filter_map(parse_chart_pt_idx)
            .max()
            .map_or(0, |m| m.saturating_add(1));
        let len = declared
            .max(max_idx)
            .min(CHART_MAX_CATEGORIES.saturating_add(1));
        if len == 0 {
            return Vec::new();
        }
        // Joined from the outer to the inner level: `2025 Q1`. The level next to the
        // chart comes first in the file.
        let levels: Vec<&XmlNode> = multi.children_named("lvl").collect();
        let mut names = vec![String::new(); len];
        for (level, node) in levels.iter().enumerate().rev() {
            let mut own = vec![""; len];
            for pt in node.children_named("pt") {
                if let Some(slot) = parse_chart_pt_idx(pt).and_then(|idx| own.get_mut(idx))
                    && let Some(v) = pt.child("v")
                {
                    *slot = v.text.trim();
                }
            }
            let mut current = "";
            for (name, own) in names.iter_mut().zip(own) {
                // An outer name stands over every place up to the next one.
                if level == 0 || !own.is_empty() {
                    current = own;
                }
                *name = clean_label(&format!("{name} {current}"));
            }
        }
        return names;
    }
    Vec::new()
}

/// The stored copy of a series' numbers, which some files keep as text.
fn value_cache(val_node: &XmlNode) -> Option<&XmlNode> {
    val_node
        .child("numRef")
        .and_then(|r| r.child("numCache"))
        .or_else(|| val_node.child("numLit"))
        .or_else(|| val_node.child("strRef").and_then(|r| r.child("strCache")))
        .or_else(|| val_node.child("strLit"))
}

fn chart_val_len(val_node: &XmlNode) -> usize {
    let Some(cache) = value_cache(val_node) else {
        return 0;
    };
    let declared = parse_chart_pt_count(cache);
    let max_idx = cache
        .children_named("pt")
        .filter_map(parse_chart_pt_idx)
        .max()
        .map_or(0, |m| m.saturating_add(1));
    declared
        .max(max_idx)
        .min(CHART_MAX_CATEGORIES.saturating_add(1))
}

fn extract_chart_values(
    val_node: &XmlNode,
    num_categories: usize,
) -> (Vec<Option<f64>>, Option<String>) {
    let Some(cache) = value_cache(val_node) else {
        return (vec![None; num_categories], None);
    };
    let format_code = cache
        .child("formatCode")
        .map(|n| n.text.trim().to_owned())
        .filter(|s| !s.is_empty());
    let mut values = vec![None; num_categories];
    for pt in cache.children_named("pt") {
        let Some(idx) = parse_chart_pt_idx(pt) else {
            continue;
        };
        let Some(slot) = values.get_mut(idx) else {
            continue;
        };
        let raw = pt.child("v").map(|v| v.text.trim()).unwrap_or("");
        if let Ok(v) = raw.parse::<f64>()
            && v.is_finite()
        {
            *slot = Some(v);
        }
    }
    (values, format_code)
}

/// How Office changes the six accents each time it goes round them again, in thousandths
/// of a percent.
const ACCENT_ROUNDS: [&[(&str, u32)]; 9] = [
    &[],
    &[("lumMod", 60_000)],
    &[("lumMod", 80_000), ("lumOff", 20_000)],
    &[("lumMod", 80_000)],
    &[("lumMod", 60_000), ("lumOff", 40_000)],
    &[("lumMod", 50_000)],
    &[("lumMod", 70_000), ("lumOff", 30_000)],
    &[("lumMod", 70_000)],
    &[("lumMod", 50_000), ("lumOff", 50_000)],
];

/// Whether series or slice `index` has the theme colour Office gives it when nobody
/// chooses one. Any other shade of the same accent is the author's.
pub(crate) fn is_default_color(holder: &XmlNode, index: usize) -> bool {
    let Some(color) = holder
        .child("solidFill")
        .and_then(|fill| fill.child("schemeClr"))
    else {
        return false;
    };
    let accent = color
        .attr("val")
        .and_then(|slot| slot.strip_prefix("accent"))
        .and_then(|number| number.parse::<usize>().ok());
    let round = ACCENT_ROUNDS
        .get((index / 6) % ACCENT_ROUNDS.len())
        .copied()
        .unwrap_or_default();
    accent == Some((index % 6).saturating_add(1))
        && color.children.len() == round.len()
        && round.iter().all(|(name, amount)| {
            color
                .child(name)
                .and_then(|change| change.attr("val"))
                .and_then(|value| value.trim().parse::<u32>().ok())
                == Some(*amount)
        })
}

/// The colour an author gave a series or slice. None when the file has none, or only the
/// theme colour its place gets by default: the chart then picks one.
fn chosen_color(holder: &XmlNode, index: usize, theme: &ThemePalette) -> Option<Color> {
    if is_default_color(holder, index) {
        return None;
    }
    resolve_solid_fill(holder, theme)
}

fn extract_chart_series_color(
    ser: &XmlNode,
    chart_kind: ChartKind,
    index: usize,
    theme: &ThemePalette,
) -> Option<Color> {
    let line = |props: &XmlNode| props.child("ln").cloned();
    let props = ser.child("spPr");
    let own_line = props.and_then(line);
    let marker = ser.child("marker").and_then(|marker| marker.child("spPr"));
    // The first fill decides, also when it is the default one.
    let holders = if chart_kind == ChartKind::Line {
        [own_line.as_ref(), props, marker]
    } else {
        [props, own_line.as_ref(), None]
    };
    holders
        .into_iter()
        .flatten()
        .find(|holder| resolve_solid_fill(holder, theme).is_some())
        .and_then(|holder| chosen_color(holder, index, theme))
}

/// The slices an author coloured; the others stay automatic.
fn extract_chart_point_colors(
    ser: &XmlNode,
    num_categories: usize,
    theme: &ThemePalette,
) -> Vec<Option<Color>> {
    let mut colors: Vec<Option<Color>> = vec![None; num_categories];
    for dpt in ser.children_named("dPt") {
        let Some(idx) = dpt
            .child("idx")
            .and_then(|n| n.attr("val"))
            .and_then(|v| v.trim().parse::<usize>().ok())
        else {
            continue;
        };
        if let Some(slot) = colors.get_mut(idx)
            && let Some(sp_pr) = dpt.child("spPr")
        {
            *slot = chosen_color(sp_pr, idx, theme);
        }
    }
    if colors.iter().all(Option::is_none) {
        colors.clear();
    }
    colors
}

#[derive(Clone)]
enum NumFmtTok {
    Literal(String),
    Digit,
    Dot,
    Percent,
    Sep,
}

/// Parse an OOXML numeric `formatCode`. Currency signs and
/// quoted units are preserved verbatim as `prefix`/`suffix` (at most
/// `CHART_MAX_AFFIX_CHARS` chars each), never converted into another currency.
fn parse_ooxml_num_fmt(code: &str) -> ChartNumberSpec {
    let section = code.split(';').next().unwrap_or("").trim();
    if section.is_empty() || section.eq_ignore_ascii_case("General") {
        return ChartNumberSpec::default();
    }

    let mut toks: Vec<NumFmtTok> = Vec::new();
    let mut chars = section.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                let mut lit = String::new();
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                    lit.push(inner);
                }
                if !lit.is_empty() {
                    toks.push(NumFmtTok::Literal(lit));
                }
            }
            '\\' => {
                if let Some(escaped) = chars.next() {
                    toks.push(NumFmtTok::Literal(escaped.to_string()));
                }
            }
            '_' | '*' => {
                // Layout spacing / fill width marker: consume the following char.
                let _ = chars.next();
            }
            '[' => {
                let mut inside = String::new();
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                    inside.push(inner);
                }
                // Locale currency tag like [$€-407] or [$₹-4009] or [$$-409].
                if let Some(rest) = inside.strip_prefix('$') {
                    let sym = rest.split('-').next().unwrap_or("").trim();
                    if !sym.is_empty() {
                        toks.push(NumFmtTok::Literal(sym.to_owned()));
                    }
                }
            }
            '%' => toks.push(NumFmtTok::Percent),
            '0' | '#' | '?' => toks.push(NumFmtTok::Digit),
            '.' => toks.push(NumFmtTok::Dot),
            ',' => toks.push(NumFmtTok::Sep),
            other => toks.push(NumFmtTok::Literal(other.to_string())),
        }
    }

    let first_digit = toks.iter().position(|t| matches!(t, NumFmtTok::Digit));
    let last_digit = toks.iter().rposition(|t| matches!(t, NumFmtTok::Digit));
    let has_percent = toks.iter().any(|t| matches!(t, NumFmtTok::Percent));

    let (Some(start), Some(end)) = (first_digit, last_digit) else {
        let fmt = if has_percent {
            ChartNumberFormat::Percent
        } else {
            ChartNumberFormat::Auto
        };
        return ChartNumberSpec {
            format: fmt,
            ..ChartNumberSpec::default()
        };
    };

    let mut has_decimal_digits = false;
    let mut saw_dot = false;
    for tok in toks.get(start..=end).into_iter().flatten() {
        match tok {
            NumFmtTok::Dot => saw_dot = true,
            NumFmtTok::Digit if saw_dot => has_decimal_digits = true,
            _ => {}
        }
    }

    let fmt = if has_percent {
        ChartNumberFormat::Percent
    } else if has_decimal_digits {
        ChartNumberFormat::Decimal
    } else {
        ChartNumberFormat::Integer
    };

    let mut prefix = String::new();
    for tok in toks.get(..start).into_iter().flatten() {
        if let NumFmtTok::Literal(s) = tok {
            prefix.push_str(s);
        }
    }
    let prefix = {
        let trimmed = prefix.trim_start();
        if trimmed.trim().is_empty() {
            None
        } else {
            Some(truncate_chars(trimmed, CHART_MAX_AFFIX_CHARS))
        }
    };

    let mut suffix = String::new();
    for tok in toks.get(end.saturating_add(1)..).into_iter().flatten() {
        if let NumFmtTok::Literal(s) = tok {
            suffix.push_str(s);
        }
    }
    let suffix = {
        let trimmed = suffix.trim_end();
        if trimmed.trim().is_empty() {
            None
        } else {
            Some(truncate_chars(trimmed, CHART_MAX_AFFIX_CHARS))
        }
    };

    let scale_commas = count_scale_commas(toks.get(end.saturating_add(1)..).unwrap_or(&[]));

    ChartNumberSpec {
        format: fmt,
        prefix,
        suffix,
        scale_commas,
    }
}

fn count_scale_commas(tail: &[NumFmtTok]) -> u32 {
    let rest = if matches!(tail.first(), Some(NumFmtTok::Dot)) {
        tail.get(1..).unwrap_or(&[])
    } else {
        tail
    };
    u32::try_from(
        rest.iter()
            .take_while(|t| matches!(t, NumFmtTok::Sep))
            .count(),
    )
    .unwrap_or(u32::MAX)
}
