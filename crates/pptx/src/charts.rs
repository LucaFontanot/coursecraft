//! Office charts: the numbers a presentation stores beside each chart, read as a
//! chart object. The embedded workbook is never opened.

use coursecraft_course::{
    CHART_DEFAULT_TEXT_SIZE, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_CHARS, CHART_MAX_SERIES,
    CHART_MAX_VALUE, Chart, ChartLabels, ChartLegend, ChartSeries, ChartType, Color, Object,
    ObjectKind, Rect, TextStyle, Timing,
};

use crate::SkipKind;
use crate::SlideContext;
use crate::master_layout::{GroupTransform, clamp_object_frame};
use crate::shapes::{normalized_pptx_rotation, xfrm_rotation};
use crate::theme::{ThemePalette, resolve_solid_fill};
use crate::xml_tree::{XmlNode, attr_flag, parse_emu, parse_emu_offset, parse_xml_tree};

/// Import one `p:graphicFrame` that shows an Office chart. A chart that cannot be
/// read is reported and left out; one that loses part of its look is reported too.
pub(crate) fn process_chart(
    frame_node: &XmlNode,
    transform: GroupTransform,
    cx: &mut SlideContext<'_, '_>,
) {
    let props = frame_node
        .child("nvGraphicFramePr")
        .and_then(|nv| nv.child("cNvPr"));
    let own_name = props
        .and_then(|p| p.attr("name"))
        .map(clean_label)
        .filter(|name| !name.is_empty());
    let shown = own_name.clone().unwrap_or_else(|| "Chart".to_owned());
    let read = read_chart(frame_node, cx)
        .and_then(|read| Ok((read, frame_rect(frame_node, transform, cx)?)));
    let ((chart, simplified), frame) = match read {
        Ok(read) => read,
        Err(reason) => {
            cx.tracker
                .report_chart(SkipKind::Chart, format!("{shown} skipped: {reason}"));
            return;
        }
    };
    if !simplified.is_empty() {
        cx.tracker.report_chart(
            SkipKind::SimplifiedChart,
            format!("{shown} simplified: {}", simplified.join("; ")),
        );
    }

    cx.tracker.chart_count = cx.tracker.chart_count.saturating_add(1);
    let count = cx.tracker.chart_count;
    let own_rotation = xfrm_rotation(frame_node.child("xfrm"));
    let frame = clamp_object_frame(frame, cx.tracker);
    cx.objects.push(Object {
        backdrop: None,
        former_group: None,
        place: None,
        phone: None,
        button_set: None,
        id: format!("chart{count}"),
        name: own_name.unwrap_or_else(|| format!("Chart {count}")),
        kind: ObjectKind::Chart { chart },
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
            .and_then(|p| p.attr("descr"))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        group: None,
        panel: None,
        rotation: normalized_pptx_rotation(transform.rotation + own_rotation),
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
) -> Result<Rect, &'static str> {
    let xfrm = frame_node.child("xfrm").ok_or("it has no position")?;
    let number = |node: &str, key: &str, parse: fn(&str) -> Option<f64>| {
        xfrm.child(node)
            .and_then(|node| node.attr(key))
            .and_then(parse)
            .ok_or("its position or size is not valid")
    };
    let (x, y, w, h) = transform.apply(
        number("off", "x", parse_emu_offset)?,
        number("off", "y", parse_emu_offset)?,
        number("ext", "cx", parse_emu)?,
        number("ext", "cy", parse_emu)?,
    );
    Ok(cx.layout.to_slide_px(x, y, w, h))
}

fn read_chart(
    frame_node: &XmlNode,
    cx: &SlideContext<'_, '_>,
) -> Result<(Chart, Vec<&'static str>), &'static str> {
    const MISSING: &str = "its chart part is missing";
    let path = frame_node
        .find_descendant("chart")
        .and_then(|chart| chart.attr("r:id"))
        .and_then(|id| cx.slide_rels.get(id))
        .and_then(|rel| rel.target.as_deref())
        .ok_or(MISSING)?;
    let bytes = cx.entries.get(path).ok_or(MISSING)?;
    let root = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|xml| parse_xml_tree(xml, path, cx.limits.max_xml_depth).ok())
        .ok_or("its chart part cannot be read")?;
    chart_from_part(&root, cx.theme, cx.layout.font_scale())
}

/// The CourseCraft type for one plot group, and whether it was a 3-D one.
/// `None` for the kinds with no counterpart.
fn plot_type(node: &XmlNode) -> Option<(ChartType, bool)> {
    let bar = || match node.child("barDir").and_then(|dir| dir.attr("val")) {
        Some("bar") => ChartType::Bar,
        _ => ChartType::Column,
    };
    match node.name.as_str() {
        "barChart" => Some((bar(), false)),
        "bar3DChart" => Some((bar(), true)),
        "lineChart" | "areaChart" => Some((ChartType::Line, false)),
        "line3DChart" | "area3DChart" => Some((ChartType::Line, true)),
        "pieChart" | "doughnutChart" | "ofPieChart" => Some((ChartType::Pie, false)),
        "pie3DChart" => Some((ChartType::Pie, true)),
        _ => None,
    }
}

/// The numbers of a series, with gaps, and how many the file says there are.
fn series_values(node: &XmlNode, note: &mut impl FnMut(&'static str)) -> (Vec<Option<f64>>, usize) {
    let cache = node
        .child("val")
        .and_then(|val| find_cache(val, &["numCache", "numLit", "strCache", "strLit"]));
    let values = cache.map_or_else(Points::default, points);
    // A chart here has no number formats: 0.25 shown as 25% becomes 25.
    let percent = cache
        .and_then(|cache| cache.child("formatCode"))
        .is_some_and(|code| format_has(&code.text, &['%']));
    if percent {
        note("percentages are written as numbers up to 100");
    }
    let mut numbers: Vec<Option<f64>> = Vec::new();
    for (index, text) in &values.items {
        let value = text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite());
        let Some(value) = value else { continue };
        // Moving the point in the text leaves no rounding behind.
        let value = if percent {
            format!("{value}e2").parse().unwrap_or(value)
        } else {
            value
        };
        if value.abs() > CHART_MAX_VALUE {
            note("numbers too large to draw are left out");
            continue;
        }
        if numbers.len() <= *index {
            numbers.resize(index.saturating_add(1), None);
        }
        if let Some(slot) = numbers.get_mut(*index) {
            *slot = Some(value);
        }
    }
    (numbers, values.count)
}

/// What the axes lose.
fn note_axes(plot: &XmlNode, kind: ChartType, note: &mut impl FnMut(&'static str)) {
    if plot.children_named("valAx").count() > 1 {
        note("all series share one axis");
    }
    let scalings = || {
        plot.children_named("valAx")
            .filter_map(|axis| axis.child("scaling"))
    };
    if scalings().any(|scaling| scaling.child("logBase").is_some()) {
        note("a logarithmic axis has even steps");
    }
    if (matches!(kind, ChartType::Column | ChartType::Line) && category_axis_reversed(plot))
        || scalings().any(is_reversed)
    {
        note("a reversed axis runs the usual way");
    }
}

/// Read a chart part (`c:chartSpace`). Returns the chart and what it lost.
fn chart_from_part(
    root: &XmlNode,
    theme: &ThemePalette,
    font_scale: f64,
) -> Result<(Chart, Vec<&'static str>), &'static str> {
    const NO_DATA: &str = "it stores no numbers";
    let chart_node = root.child("chart").ok_or(NO_DATA)?;
    let plot = chart_node.child("plotArea").ok_or(NO_DATA)?;
    let mut lost: Vec<&'static str> = Vec::new();
    let mut note = |text: &'static str| {
        if !lost.contains(&text) {
            lost.push(text);
        }
    };

    let mut plots: Vec<(&XmlNode, ChartType)> = Vec::new();
    let mut unsupported = false;
    for node in plot.children.iter().filter(|n| n.name.ends_with("Chart")) {
        let Some((kind, three_d)) = plot_type(node) else {
            unsupported = true;
            continue;
        };
        if three_d {
            note("3-D is drawn flat");
        }
        match node.name.as_str() {
            "areaChart" | "area3DChart" => note("areas are drawn as lines"),
            "doughnutChart" => note("the ring is drawn as a pie"),
            "ofPieChart" => note("the second pie is joined to the first"),
            _ => {}
        }
        let grouping = node.child("grouping").and_then(|g| g.attr("val"));
        if matches!(grouping, Some("stacked" | "percentStacked")) {
            note("stacked values are drawn side by side");
        }
        plots.push((node, kind));
    }
    let Some(&(_, kind)) = plots.first() else {
        return Err(if unsupported {
            "this kind of chart has no counterpart"
        } else {
            NO_DATA
        });
    };
    if unsupported {
        note("a part with no counterpart is left out");
    }
    if plots.iter().any(|(_, other)| *other != kind) {
        note("combined types are drawn as one");
    }
    note_axes(plot, kind, &mut note);

    let mut nodes: Vec<&XmlNode> = plots
        .iter()
        .flat_map(|(node, _)| node.children_named("ser"))
        .collect();
    let limit = if kind == ChartType::Pie {
        1
    } else {
        CHART_MAX_SERIES
    };
    if nodes.len() > limit {
        note(if kind == ChartType::Pie {
            "only the first series is kept"
        } else {
            "only the first 12 series are kept"
        });
        nodes.truncate(limit);
    }

    let from_1904 = switched_on(root, "date1904");
    let mut categories: Vec<String> = Vec::new();
    let mut count = 0_usize;
    let mut series = Vec::new();
    for node in nodes {
        let (names, name_count) = node
            .child("cat")
            .map_or((Vec::new(), 0), |cat| category_names(cat, from_1904));
        if names.len() > categories.len() {
            categories = names;
        }
        let (numbers, value_count) = series_values(node, &mut note);
        count = count.max(name_count).max(value_count);
        let own_color = own_color(node, theme);
        if kind == ChartType::Pie && node.children_named("dPt").any(|p| own_color_set(p, theme)) {
            note("slices take their colours from the theme");
        }
        if kind != ChartType::Pie && node.children_named("dPt").any(is_painted) {
            note("a bar or point with its own colour takes that of its series");
        }
        if is_hidden(node, kind) {
            note("a hidden series is drawn");
        }
        series.push(ChartSeries {
            name: node.child("tx").map(series_name).unwrap_or_default(),
            values: numbers,
            color: own_color.filter(|_| kind != ChartType::Pie),
        });
    }
    if count > CHART_MAX_CATEGORIES {
        note("only the first 100 categories are kept");
        count = CHART_MAX_CATEGORIES;
    }
    if count == 0 || series.iter().all(|s| s.values.iter().all(Option::is_none)) {
        return Err(NO_DATA);
    }
    categories.resize(count, String::new());
    for (index, name) in categories.iter_mut().enumerate() {
        if name.is_empty() {
            *name = index.saturating_add(1).to_string();
        }
    }
    // An Office bar chart counts its categories up from the axis at the bottom,
    // unless the axis is reversed; a CourseCraft one starts at the top.
    if kind == ChartType::Bar && !category_axis_reversed(plot) {
        categories.reverse();
        for one in &mut series {
            one.values.resize(count, None);
            one.values.reverse();
        }
    }

    let legend_at = chart_node
        .child("legend")
        .and_then(|legend| legend.child("legendPos"))
        .and_then(|pos| pos.attr("val"));
    if legend_at == Some("l") {
        note("the legend moves to the right");
    }

    let title = chart_title(chart_node, &series);
    let style = text_style(root, theme, font_scale);
    let labels = value_labels(plots.iter().map(|(node, _)| *node));
    Ok((
        Chart {
            chart: kind,
            title,
            categories,
            series,
            legend: legend(chart_node),
            labels,
            style,
        },
        lost,
    ))
}

/// Text made fit for a chart label: one line, within the length limit.
fn clean_label(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(CHART_MAX_LABEL_CHARS)
        .collect()
}

/// The first stored copy of a reference's cells, by element name.
fn find_cache<'a>(node: &'a XmlNode, names: &[&str]) -> Option<&'a XmlNode> {
    names.iter().find_map(|name| node.find_descendant(name))
}

/// Points of a cache: their place and text, and how many places there are.
#[derive(Default)]
struct Points {
    items: Vec<(usize, String)>,
    count: usize,
}

/// Read a cache. Places past the category limit are counted but not kept, so a
/// made-up index cannot grow the data.
fn points(cache: &XmlNode) -> Points {
    let mut out = Points {
        items: Vec::new(),
        count: cache
            .child("ptCount")
            .and_then(|c| c.attr("val"))
            .and_then(|val| val.trim().parse::<usize>().ok())
            .unwrap_or(0),
    };
    for point in cache.children_named("pt") {
        let Some(index) = point
            .attr("idx")
            .and_then(|idx| idx.trim().parse::<usize>().ok())
        else {
            continue;
        };
        out.count = out.count.max(index.saturating_add(1));
        if index < CHART_MAX_CATEGORIES
            && let Some(value) = point.child("v")
        {
            out.items.push((index, value.text.clone()));
        }
    }
    out
}

/// Category names by place, and how many categories there are. Names on several
/// levels are joined from the outer to the inner one: `2025 Q1`.
fn category_names(cat: &XmlNode, from_1904: bool) -> (Vec<String>, usize) {
    if let Some(cache) = cat.find_descendant("multiLvlStrCache") {
        // The level next to the chart comes first in the file.
        let levels: Vec<Points> = cache.children_named("lvl").map(points).collect();
        let count = levels
            .iter()
            .map(|level| level.count)
            .fold(points(cache).count, usize::max);
        let mut names = vec![String::new(); count.min(CHART_MAX_CATEGORIES)];
        for (level, read) in levels.iter().enumerate().rev() {
            let mut own = vec![""; names.len()];
            for (index, text) in &read.items {
                if let Some(slot) = own.get_mut(*index) {
                    *slot = text.trim();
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
        return (names, count);
    }
    let Some(cache) = find_cache(cat, &["strCache", "strLit", "numCache", "numLit"]) else {
        return (Vec::new(), 0);
    };
    // A year or a day makes a date.
    let dated = cache
        .child("formatCode")
        .is_some_and(|code| format_has(&code.text, &['y', 'Y', 'd', 'D']));
    let read = points(cache);
    let mut names: Vec<String> = Vec::new();
    for (index, text) in read.items {
        if names.len() <= index {
            names.resize(index.saturating_add(1), String::new());
        }
        if let Some(slot) = names.get_mut(index) {
            *slot = dated
                .then(|| date_text(&text, from_1904))
                .flatten()
                .unwrap_or_else(|| clean_label(&text));
        }
    }
    (names, read.count)
}

/// Whether a number format uses one of `marks`, outside quoted text and brackets. The
/// character after `\`, `_` or `*` is shown, left as a space or repeated: no mark.
fn format_has(code: &str, marks: &[char]) -> bool {
    let (mut quoted, mut bracket) = (false, false);
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' | '_' | '*' if !quoted && !bracket => {
                chars.next();
            }
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            c if !quoted && !bracket && marks.contains(&c) => return true,
            _ => {}
        }
    }
    false
}

/// A stored day number as `YYYY-MM-DD`. Days are counted from the end of 1899, as
/// spreadsheets do, or from 1904 when the chart says so; numbers before March 1900 or
/// past the year 9999 are not dates.
fn date_text(text: &str, from_1904: bool) -> Option<String> {
    let serial = text.trim().parse::<f64>().ok()?;
    let serial = if from_1904 { serial + 1462.0 } else { serial };
    if !(61.0..2_958_466.0).contains(&serial) {
        return None;
    }
    // Days since 1 March of year 0, then years of 146 097 days per 400 of them.
    let days = serial.floor() as i64 + 693_899;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = era * 400 + year_of_era + i64::from(month <= 2);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

fn series_name(tx: &XmlNode) -> String {
    find_cache(tx, &["strCache", "strLit"])
        .and_then(|cache| cache.child("pt"))
        .and_then(|point| point.child("v"))
        .or_else(|| tx.child("v"))
        .map(|value| clean_label(&value.text))
        .unwrap_or_default()
}

/// The colour the author picked for a series. A colour that names a theme slot is
/// what Office writes by itself: the chart then picks from the theme, which keeps
/// neighbours apart and follows a change of theme.
fn own_color(node: &XmlNode, theme: &ThemePalette) -> Option<Color> {
    let props = node.child("spPr")?;
    let holder = if props.child("solidFill").is_some() {
        props
    } else {
        props.child("ln")?
    };
    holder.child("solidFill")?.child("srgbClr")?;
    resolve_solid_fill(holder, theme)
}

fn own_color_set(node: &XmlNode, theme: &ThemePalette) -> bool {
    own_color(node, theme).is_some()
}

fn category_axis_reversed(plot: &XmlNode) -> bool {
    ["catAx", "dateAx"]
        .iter()
        .find_map(|name| plot.child(name))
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
fn is_hidden(series: &XmlNode, kind: ChartType) -> bool {
    let Some(props) = series.child("spPr") else {
        return false;
    };
    let line = props.child("ln");
    if kind == ChartType::Line {
        let no_marker = series
            .child("marker")
            .and_then(|marker| marker.child("symbol"))
            .and_then(|symbol| symbol.attr("val"))
            == Some("none");
        return no_marker && line.is_some_and(|line| line.child("noFill").is_some());
    }
    props.child("noFill").is_some() && line.is_none_or(|line| line.child("solidFill").is_none())
}

/// An on/off child element. Without a value it means on.
fn switched_on(node: &XmlNode, name: &str) -> bool {
    node.child(name)
        .is_some_and(|child| child.attr("val").is_none() || attr_flag(child, "val"))
}

/// The title's words; a title without words of its own shows the only series' name.
fn chart_title(chart_node: &XmlNode, series: &[ChartSeries]) -> String {
    let Some(title) = chart_node.child("title") else {
        return String::new();
    };
    let Some(tx) = title.child("tx") else {
        return match series {
            [only] => only.name.clone(),
            _ => String::new(),
        };
    };
    let Some(rich) = tx.child("rich") else {
        return series_name(tx);
    };
    let paragraphs: Vec<String> = rich
        .children_named("p")
        .map(|paragraph| {
            paragraph
                .children
                .iter()
                .filter_map(|run| match run.name.as_str() {
                    "br" => Some(" "),
                    _ => run.child("t").map(|t| t.text.as_str()),
                })
                .collect()
        })
        .collect();
    clean_label(&paragraphs.join(" "))
}

fn legend(chart_node: &XmlNode) -> ChartLegend {
    let Some(legend) = chart_node.child("legend") else {
        return ChartLegend::None;
    };
    match legend.child("legendPos").and_then(|pos| pos.attr("val")) {
        Some("b") => ChartLegend::Bottom,
        Some("t") => ChartLegend::Top,
        _ => ChartLegend::Right,
    }
}

/// What the labels write, from the plot groups and their series.
fn value_labels<'a>(plots: impl Iterator<Item = &'a XmlNode>) -> ChartLabels {
    let mut found = ChartLabels::None;
    for plot in plots {
        for holder in std::iter::once(plot).chain(plot.children_named("ser")) {
            let Some(labels) = holder.child("dLbls") else {
                continue;
            };
            if switched_on(labels, "delete") {
                continue;
            }
            if switched_on(labels, "showPercent") {
                return ChartLabels::Percent;
            }
            if switched_on(labels, "showVal") {
                found = ChartLabels::Value;
            }
        }
    }
    found
}

/// The text settings of the whole chart. What the part leaves out comes from the
/// deck's theme.
fn text_style(root: &XmlNode, theme: &ThemePalette, font_scale: f64) -> TextStyle {
    let run = root
        .child("txPr")
        .and_then(|text| text.find_descendant("defRPr"));
    let size = run
        .and_then(|run| run.attr("sz"))
        .and_then(|size| size.trim().parse::<f64>().ok())
        .map(|size| size / 100.0 * (4.0 / 3.0) * font_scale)
        .filter(|size| size.is_finite() && *size > 0.0)
        .map_or(CHART_DEFAULT_TEXT_SIZE, |size| {
            size.clamp(1.0, 400.0) as f32
        });
    let theme_text = || {
        theme
            .slot_rgb("tx1")
            .map(|(r, g, b)| Color(format!("#{r:02X}{g:02X}{b:02X}")))
    };
    let defaults = TextStyle::default();
    TextStyle {
        font: run
            .and_then(|run| run.child("latin"))
            .and_then(|latin| latin.attr("typeface"))
            .map(str::trim)
            .filter(|font| !font.is_empty())
            .unwrap_or("+mn-lt")
            .to_owned(),
        size,
        color: run
            .and_then(|run| resolve_solid_fill(run, theme))
            .or_else(theme_text)
            .unwrap_or_else(|| defaults.color.clone()),
        bold: run.is_some_and(|run| attr_flag(run, "b")),
        italic: run.is_some_and(|run| attr_flag(run, "i")),
        ..defaults
    }
}
