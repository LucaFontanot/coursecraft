//! Table and chart import helpers for PPTX.

use std::collections::{BTreeMap, HashMap};

use coursecraft_course::{
    CHART_MAX_AFFIX_CHARS, CHART_MAX_AXIS_BOUND, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES,
    CHART_MAX_SERIES, ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Color,
    DashStyle, LineJoin, Object, ObjectKind, Outline, TableBorders, TableCell, TableRow, Theme,
    Timing, VAlign, chart_default_series_color, normalize_table_fractions,
};

use crate::SkipKind;
use crate::SlideContext;
use crate::archive::{Entries, is_safe_relative_path};
use crate::master_layout::{GroupTransform, SlideLayout, clamp_object_frame};
use crate::shapes::{
    extract_dash_from_ln, extract_join_from_ln, normalized_pptx_rotation, xfrm_flips, xfrm_rotation,
};
use crate::text::{TextLinkContext, extract_text_runs};
use crate::theme::{ThemePalette, resolve_first_color_child, resolve_solid_fill};
use crate::xml_tree::{XmlNode, attr_flag, attr_span, parse_emu, parse_emu_offset, parse_xml_tree};

#[derive(Debug, Clone, Default)]
struct TablePartStyle {
    fill: Option<Color>,
    text_color: Option<Color>,
    bold: Option<bool>,
    border: Option<Outline>,
}

#[derive(Debug, Clone, Default)]
struct TableStyleDef {
    whole: TablePartStyle,
    first_row: TablePartStyle,
    last_row: TablePartStyle,
    first_col: TablePartStyle,
    last_col: TablePartStyle,
    band1_h: TablePartStyle,
    band2_h: TablePartStyle,
    band1_v: TablePartStyle,
    band2_v: TablePartStyle,
}

fn parse_table_part_style(node: &XmlNode, theme: &ThemePalette) -> TablePartStyle {
    let tc_style = node.child("tcStyle");
    let fill = tc_style
        .and_then(|s| s.child("fill"))
        .and_then(|f| resolve_solid_fill(f, theme));
    let border = tc_style.and_then(|s| s.child("tcBdr")).and_then(|bdr| {
        ["insideH", "insideV", "top", "bottom", "left", "right"]
            .iter()
            .find_map(|side| {
                let ln = bdr.child(side)?.child("ln")?;
                if ln.child("noFill").is_some() {
                    return None;
                }
                let color = resolve_solid_fill(ln, theme)?;
                let width = ln
                    .attr("w")
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .map_or(1.0, |emu| (emu / 12700.0) as f32)
                    .clamp(0.5, 10.0);
                let (join, miter_limit) = extract_join_from_ln(ln);
                Some(Outline {
                    color,
                    width,
                    dash: DashStyle::Solid,
                    dash_pattern: None,
                    join,
                    miter_limit,
                })
            })
    });
    let tx_style = node.child("tcTxStyle");
    let text_color = tx_style.and_then(|t| resolve_first_color_child(t, theme));
    let bold = tx_style
        .and_then(|t| t.attr("b"))
        .map(|b| b == "on" || b == "1");
    TablePartStyle {
        fill,
        text_color,
        bold,
        border,
    }
}

#[derive(Default)]
pub(crate) struct TableStyleSet {
    styles: HashMap<String, TableStyleDef>,
}

pub(crate) fn parse_table_styles(entries: &Entries<'_>, theme: &ThemePalette) -> TableStyleSet {
    let mut set = TableStyleSet::default();
    let Some(bytes) = entries.get("ppt/tableStyles.xml") else {
        return set;
    };
    let Ok(xml_str) = std::str::from_utf8(&bytes) else {
        return set;
    };
    let Ok(root) = parse_xml_tree(xml_str, "ppt/tableStyles.xml", 32) else {
        return set;
    };
    for style_node in root.children_named("tblStyle") {
        let Some(id) = style_node.attr("styleId") else {
            continue;
        };
        let mut def = TableStyleDef::default();
        if let Some(part) = style_node.child("wholeTbl") {
            def.whole = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("firstRow") {
            def.first_row = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("lastRow") {
            def.last_row = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("firstCol") {
            def.first_col = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("lastCol") {
            def.last_col = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("band1H") {
            def.band1_h = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("band2H") {
            def.band2_h = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("band1V") {
            def.band1_v = parse_table_part_style(part, theme);
        }
        if let Some(part) = style_node.child("band2V") {
            def.band2_v = parse_table_part_style(part, theme);
        }
        set.styles.insert(id.to_ascii_uppercase(), def);
    }
    set
}

pub(crate) fn blend_hex_colors(a: &str, b: &str, t: f32) -> Color {
    let parse = |s: &str| -> (f32, f32, f32) {
        let h = s.trim_start_matches('#');
        if h.len() >= 6 && h.is_ascii() {
            let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f32;
            let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f32;
            let bl = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f32;
            (r, g, bl)
        } else {
            (217.0, 217.0, 217.0)
        }
    };
    let (ar, ag, ab) = parse(a);
    let (br, bg, bb) = parse(b);
    let t = t.clamp(0.0, 1.0);
    let mix = |x: f32, y: f32| (x + (y - x) * t).round().clamp(0.0, 255.0) as u8;
    Color(format!(
        "#{:02X}{:02X}{:02X}",
        mix(ar, br),
        mix(ag, bg),
        mix(ab, bb)
    ))
}

fn default_table_grid_outline(layout: SlideLayout) -> Outline {
    Outline {
        color: Color("#000000".to_string()),
        width: ((12_700.0 * layout.scale) as f32).clamp(0.5, 50.0),
        dash: DashStyle::Solid,
        dash_pattern: None,
        join: LineJoin::Miter,
        miter_limit: None,
    }
}

fn builtin_table_style(
    style_id: &str,
    theme: &ThemePalette,
    layout: SlideLayout,
) -> Option<TableStyleDef> {
    let id = style_id.trim().to_ascii_uppercase();
    // Standard Office built-in Medium Style 2 (Accent 1..6) and Light/No-Style grids.
    let accent_key = match id.as_str() {
        "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" | "{9DCAF9ED-07DC-4A11-8D7F-57B35C25682E}" => {
            Some("accent1")
        }
        "{21E4AEA4-8DFA-4A89-87EB-49C32662AFE0}" | "{D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7}" => {
            Some("accent2")
        }
        "{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}" | "{18603FDC-E32A-4AB5-989C-0864C322B819}" => {
            Some("accent3")
        }
        "{00A15C55-8517-42AA-B614-E9B94910E393}" | "{306799F8-075E-4A3A-A7F6-7FBC6576F1A4}" => {
            Some("accent4")
        }
        "{7DF18680-E054-41AD-8BC1-D1AEF772440D}" | "{E269D01E-BC32-4049-B463-5C60D7B0CCD2}" => {
            Some("accent5")
        }
        "{93296810-A885-4BE3-A3E7-6D5BEEA58F35}" | "{B508A5F1-E17E-4042-9D08-0E8B325DF00B}" => {
            Some("accent6")
        }
        "{5940675A-B579-460E-94D1-54222C63F5DA}" => {
            return Some(TableStyleDef {
                whole: TablePartStyle {
                    border: Some(default_table_grid_outline(layout)),
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        "{2D5ABB26-0587-4C30-8999-92F81FD0307C}" => {
            return Some(TableStyleDef::default());
        }
        _ => None,
    }?;
    let accent = theme
        .slots
        .get(accent_key)
        .map(|&(r, g, b)| Color(format!("#{r:02X}{g:02X}{b:02X}")))
        .unwrap_or_else(|| Color("#4472C4".to_string()));
    let band1 = blend_hex_colors("#FFFFFF", &accent.0, 0.22);
    let band2 = blend_hex_colors("#FFFFFF", &accent.0, 0.10);
    let border = Some(Outline {
        color: Color("#FFFFFF".to_string()),
        width: 1.0,
        dash: DashStyle::Solid,
        dash_pattern: None,
        join: LineJoin::Miter,
        miter_limit: None,
    });
    Some(TableStyleDef {
        whole: TablePartStyle {
            fill: Some(band2.clone()),
            border: border.clone(),
            ..Default::default()
        },
        first_row: TablePartStyle {
            fill: Some(accent),
            text_color: Some(Color("#FFFFFF".to_string())),
            bold: Some(true),
            border: border.clone(),
        },
        last_row: TablePartStyle {
            bold: Some(true),
            border: border.clone(),
            ..Default::default()
        },
        first_col: TablePartStyle {
            bold: Some(true),
            ..Default::default()
        },
        last_col: TablePartStyle {
            bold: Some(true),
            ..Default::default()
        },
        band1_h: TablePartStyle {
            fill: Some(band1),
            border,
            ..Default::default()
        },
        band2_h: TablePartStyle {
            fill: Some(band2),
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Import one `p:graphicFrame` whose graphic data holds an `a:tbl`.
pub(crate) fn process_table(
    frame_node: &XmlNode,
    transform: GroupTransform,
    cx: &mut SlideContext<'_, '_>,
) {
    let Some(tbl) = frame_node.find_descendant("tbl") else {
        return;
    };
    let Some(xfrm) = frame_node.child("xfrm") else {
        cx.tracker.report_skip(
            SkipKind::InvalidGeometry,
            "Table missing its graphic frame position",
        );
        return;
    };
    let (Some(off), Some(ext)) = (xfrm.child("off"), xfrm.child("ext")) else {
        cx.tracker.report_skip(
            SkipKind::InvalidGeometry,
            "Table missing off or ext geometry",
        );
        return;
    };
    let (Some(x), Some(y), Some(w), Some(h)) = (
        off.attr("x").and_then(parse_emu_offset),
        off.attr("y").and_then(parse_emu_offset),
        ext.attr("cx").and_then(parse_emu),
        ext.attr("cy").and_then(parse_emu),
    ) else {
        cx.tracker.report_skip(
            SkipKind::InvalidGeometry,
            "Table EMU coordinates invalid or huge",
        );
        return;
    };
    let own_rotation = xfrm_rotation(Some(xfrm));
    let (own_flip_h, own_flip_v) = xfrm_flips(Some(xfrm));
    let (root_x, root_y, root_w, root_h) = transform.apply(x, y, w, h);
    let frame = cx.layout.to_slide_px(root_x, root_y, root_w, root_h);

    let rows_nodes: Vec<&XmlNode> = tbl.children_named("tr").collect();
    let grid_nodes: Vec<&XmlNode> = tbl
        .child("tblGrid")
        .map(|grid| grid.children_named("gridCol").collect())
        .unwrap_or_default();
    let mut column_count = grid_nodes.len();
    if column_count == 0 {
        column_count = rows_nodes
            .iter()
            .map(|row| row.children_named("tc").count())
            .max()
            .unwrap_or(0);
    }
    if rows_nodes.is_empty() || column_count == 0 {
        return;
    }
    // Check the size before any allocation: a hostile grid of thousands of
    // columns and rows would otherwise build millions of cells (N80). The
    // model refuses such a table anyway.
    if rows_nodes.len() > coursecraft_course::TABLE_MAX_AXIS
        || column_count > coursecraft_course::TABLE_MAX_AXIS
        || rows_nodes.len().saturating_mul(column_count) > coursecraft_course::TABLE_MAX_CELLS
    {
        cx.tracker.report_skip(
            SkipKind::Table,
            format!(
                "Table with {} rows and {column_count} columns is too large and was skipped",
                rows_nodes.len()
            ),
        );
        return;
    }

    let mut column_widths: Vec<f64> = grid_nodes
        .iter()
        .filter_map(|node| node.attr("w").and_then(parse_emu))
        .collect();
    if column_widths.len() != column_count || !column_widths.iter().all(|value| *value > 0.0) {
        column_widths = vec![1.0; column_count];
    }
    let mut columns: Vec<f32> = column_widths.iter().map(|value| *value as f32).collect();
    normalize_table_fractions(&mut columns);

    let mut row_heights: Vec<f64> = rows_nodes
        .iter()
        .map(|node| node.attr("h").and_then(parse_emu).unwrap_or(0.0))
        .collect();
    if !row_heights.iter().all(|value| *value > 0.0) {
        row_heights = vec![1.0; rows_nodes.len()];
    }
    let mut heights: Vec<f32> = row_heights.iter().map(|value| *value as f32).collect();
    normalize_table_fractions(&mut heights);

    let tbl_pr = tbl.child("tblPr");
    let first_row = tbl_pr.is_some_and(|p| attr_flag(p, "firstRow"));
    let last_row = tbl_pr.is_some_and(|p| attr_flag(p, "lastRow"));
    let first_col = tbl_pr.is_some_and(|p| attr_flag(p, "firstCol"));
    let last_col = tbl_pr.is_some_and(|p| attr_flag(p, "lastCol"));
    let band_row = tbl_pr.is_some_and(|p| attr_flag(p, "bandRow"));
    let band_col = tbl_pr.is_some_and(|p| attr_flag(p, "bandCol"));
    let explicit_style_id = tbl_pr
        .and_then(|p| p.child("tableStyleId"))
        .map(|n| n.text.trim())
        .filter(|s| !s.is_empty());
    let lookup_style = |id: &str| -> Option<TableStyleDef> {
        let upper = id.to_ascii_uppercase();
        cx.table_styles
            .styles
            .get(&upper)
            .cloned()
            .or_else(|| builtin_table_style(&upper, cx.theme, *cx.layout))
    };
    let (table_style, apply_default_grid) = match explicit_style_id {
        Some(raw_id) => match lookup_style(raw_id) {
            Some(style) => (Some(style), false),
            None => {
                cx.tracker.report_skip(
                    SkipKind::Table,
                    format!("Table style {raw_id} not recognized; borders may differ"),
                );
                (None, false)
            }
        },
        None => (None, true),
    };

    let links = TextLinkContext {
        slide_rels: cx.slide_rels,
        slide_parts: cx.slide_parts,
    };
    let mut rows: Vec<TableRow> = Vec::with_capacity(rows_nodes.len());
    let mut border_acc = TableBorderAccumulator::default();

    for (row_index, row_node) in rows_nodes.iter().enumerate() {
        let mut cells: Vec<TableCell> = Vec::with_capacity(column_count);
        let mut column = 0usize;
        let mut remaining_h_merge = 0usize;
        for cell_node in row_node.children_named("tc") {
            if column >= column_count {
                break;
            }
            let h_merge = attr_flag(cell_node, "hMerge");
            let v_merge = attr_flag(cell_node, "vMerge");
            if h_merge && remaining_h_merge > 0 {
                remaining_h_merge -= 1;
                continue;
            }
            let col_span =
                attr_span(cell_node, "gridSpan").min(column_count.saturating_sub(column));
            let row_span = attr_span(cell_node, "rowSpan")
                .min(rows_nodes.len().saturating_sub(row_index).max(1));
            let merged = h_merge || v_merge;
            let props = cell_node.child("tcPr");
            if merged {
                cells.push(TableCell::default());
                column = column.saturating_add(1);
            } else {
                let mut part_fill: Option<Color> = None;
                let mut part_text_color: Option<Color> = None;
                let mut part_bold = false;
                if let Some(style) = &table_style {
                    let mut apply_part = |part: &TablePartStyle| {
                        if let Some(f) = &part.fill {
                            part_fill = Some(f.clone());
                        }
                        if let Some(tc) = &part.text_color {
                            part_text_color = Some(tc.clone());
                        }
                        if let Some(b) = part.bold {
                            part_bold = b;
                        }
                    };
                    apply_part(&style.whole);
                    if band_row {
                        let data_idx = row_index.saturating_sub(usize::from(first_row));
                        if !(first_row && row_index == 0) {
                            if data_idx % 2 == 0 {
                                apply_part(&style.band1_h);
                            } else {
                                apply_part(&style.band2_h);
                            }
                        }
                    }
                    if band_col {
                        let data_col = column.saturating_sub(usize::from(first_col));
                        if !(first_col && column == 0) {
                            if data_col % 2 == 0 {
                                apply_part(&style.band1_v);
                            } else {
                                apply_part(&style.band2_v);
                            }
                        }
                    }
                    if first_col && column == 0 {
                        apply_part(&style.first_col);
                    }
                    if last_col && column.saturating_add(col_span) >= column_count {
                        apply_part(&style.last_col);
                    }
                    if last_row && row_index + 1 == rows_nodes.len() {
                        apply_part(&style.last_row);
                    }
                    if first_row && row_index == 0 {
                        apply_part(&style.first_row);
                    }
                }

                let cell_fill = props
                    .and_then(|p| table_cell_fill(p, cx.theme))
                    .or(part_fill);
                let tc_valign = props.and_then(|p| p.attr("anchor")).map(|a| match a {
                    "ctr" => VAlign::Middle,
                    "b" => VAlign::Bottom,
                    _ => VAlign::Top,
                });
                let cell = cell_node
                    .child("txBody")
                    .map(|body| {
                        let mut info =
                            extract_text_runs(body, *cx.layout, Some(links), cx.theme, None);
                        if info.replaced_bullets > 0 {
                            cx.tracker.report_skip(
                                SkipKind::BulletSymbol,
                                "Bullet symbol replaced with a plain bullet",
                            );
                        }
                        if let Some(tc) = &part_text_color {
                            for run in &mut info.runs {
                                if run.color.is_none() {
                                    run.color = Some(tc.clone());
                                }
                            }
                            info.style.color = tc.clone();
                        }
                        if part_bold {
                            for run in &mut info.runs {
                                if run.bold.is_none() {
                                    run.bold = Some(true);
                                }
                            }
                        }
                        let has_body_anchor = body
                            .child("bodyPr")
                            .and_then(|bp| bp.attr("anchor"))
                            .is_some();
                        if !has_body_anchor && let Some(v) = tc_valign {
                            info.style.valign = v;
                        }
                        TableCell {
                            text: info.text,
                            style: info.style.clone(),
                            runs: info.runs,
                            paragraphs: info.paragraphs,
                            fill: cell_fill.clone(),
                            row_span: u8::try_from(row_span.max(1)).unwrap_or(u8::MAX),
                            col_span: u8::try_from(col_span.max(1)).unwrap_or(u8::MAX),
                            valign: info.style.valign,
                            ..TableCell::default()
                        }
                    })
                    .unwrap_or_else(|| TableCell {
                        fill: cell_fill,
                        row_span: u8::try_from(row_span.max(1)).unwrap_or(u8::MAX),
                        col_span: u8::try_from(col_span.max(1)).unwrap_or(u8::MAX),
                        valign: tc_valign.unwrap_or(VAlign::Top),
                        ..TableCell::default()
                    });
                border_acc.record_cell(
                    props,
                    column,
                    col_span,
                    column_count,
                    row_index,
                    row_span,
                    rows_nodes.len(),
                    *cx.layout,
                    cx.theme,
                );
                let span = col_span.max(1);
                cells.push(cell);
                for _ in 1..span {
                    cells.push(TableCell::default());
                }
                remaining_h_merge = span.saturating_sub(1);
                column = column.saturating_add(span);
            }
        }
        cells.resize(column_count, TableCell::default());
        rows.push(TableRow {
            height: heights.get(row_index).copied().unwrap_or(1.0),
            cells,
        });
    }

    let borders = border_acc.finish(table_style.as_ref(), apply_default_grid, *cx.layout);

    cx.tracker.table_count = cx.tracker.table_count.saturating_add(1);
    let name = frame_node
        .child("nvGraphicFramePr")
        .and_then(|nv| nv.child("cNvPr"))
        .and_then(|c| c.attr("name"))
        .unwrap_or("")
        .to_string();
    let id = format!("table{}", cx.tracker.table_count);
    let name = if name.is_empty() {
        format!("Table {}", cx.tracker.table_count)
    } else {
        name
    };
    let frame = clamp_object_frame(frame, cx.tracker);
    cx.objects.push(Object {
        former_group: None,
        place: None,
        button_set: None,
        id,
        name,
        kind: ObjectKind::Table {
            columns,
            rows,
            borders,
            header_row: first_row,
            // A resolved table style already gave the header cells their look.
            plain_header: first_row && table_style.is_some(),
            total_row: last_row,
            first_column: first_col,
            last_column: last_col,
            banded_rows: band_row,
            banded_columns: band_col,
            style: None,
        },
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
        description: None,
        group: None,
        panel: None,
        rotation: normalized_pptx_rotation(transform.rotation + own_rotation),
        flip_h: transform.flip_h ^ own_flip_h,
        flip_v: transform.flip_v ^ own_flip_v,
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

fn table_cell_fill(props: &XmlNode, theme: &ThemePalette) -> Option<Color> {
    resolve_solid_fill(props, theme)
}

enum SideLine {
    Solid(Outline),
    ExplicitNone,
    Inherited,
}

#[derive(Default)]
struct TableBorderAccumulator {
    outer_borders: Vec<Outline>,
    inner_borders: Vec<Outline>,
    outer_explicit_none: bool,
    outer_inherited: bool,
    inner_explicit_none: bool,
    inner_inherited: bool,
}

impl TableBorderAccumulator {
    #[allow(clippy::too_many_arguments)]
    fn record_cell(
        &mut self,
        props: Option<&XmlNode>,
        column: usize,
        col_span: usize,
        column_count: usize,
        row_index: usize,
        row_span: usize,
        row_count: usize,
        layout: SlideLayout,
        theme: &ThemePalette,
    ) {
        for (side, outer) in [
            ("lnL", column == 0),
            ("lnR", column.saturating_add(col_span) >= column_count),
            ("lnT", row_index == 0),
            ("lnB", row_index.saturating_add(row_span) >= row_count),
        ] {
            let side_line = match props {
                Some(p) => table_side_outline(p, side, layout, theme),
                None => SideLine::Inherited,
            };
            match (side_line, outer) {
                (SideLine::Solid(outline), true) => self.outer_borders.push(outline),
                (SideLine::Solid(outline), false) => self.inner_borders.push(outline),
                (SideLine::ExplicitNone, true) => self.outer_explicit_none = true,
                (SideLine::ExplicitNone, false) => self.inner_explicit_none = true,
                (SideLine::Inherited, true) => self.outer_inherited = true,
                (SideLine::Inherited, false) => self.inner_inherited = true,
            }
        }
    }

    fn finish(
        self,
        table_style: Option<&TableStyleDef>,
        apply_default_grid: bool,
        layout: SlideLayout,
    ) -> TableBorders {
        let style_border = table_style.and_then(|s| {
            s.whole
                .border
                .clone()
                .or_else(|| s.first_row.border.clone())
        });
        let resolve = |explicit: &[Outline], all_none: bool| -> Option<Outline> {
            if let Some(dom) = dominant_outline(explicit) {
                return Some(dom);
            }
            if table_style.is_some() {
                if all_none { None } else { style_border.clone() }
            } else if apply_default_grid {
                if all_none {
                    None
                } else {
                    Some(default_table_grid_outline(layout))
                }
            } else {
                None
            }
        };
        TableBorders {
            outer: resolve(
                &self.outer_borders,
                self.outer_explicit_none && !self.outer_inherited,
            ),
            inner: resolve(
                &self.inner_borders,
                self.inner_explicit_none && !self.inner_inherited,
            ),
            hide_style_edges: false,
        }
    }
}

fn table_side_outline(
    props: &XmlNode,
    side: &str,
    layout: SlideLayout,
    theme: &ThemePalette,
) -> SideLine {
    let Some(line) = props.child(side) else {
        return SideLine::Inherited;
    };
    if line.child("noFill").is_some() {
        return SideLine::ExplicitNone;
    }
    let color = resolve_solid_fill(line, theme).unwrap_or_else(|| Color("#000000".to_string()));
    let width = line
        .attr("w")
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map_or(1.0, |emu| (emu * layout.scale) as f32)
        .clamp(0.0, 50.0);
    if width <= 0.0 {
        return SideLine::ExplicitNone;
    }
    let (dash, dash_pattern) = extract_dash_from_ln(line);
    let (join, miter_limit) = extract_join_from_ln(line);
    SideLine::Solid(Outline {
        color,
        width,
        dash,
        dash_pattern,
        join,
        miter_limit,
    })
}

fn dominant_outline(candidates: &[Outline]) -> Option<Outline> {
    let mut counts: BTreeMap<String, (usize, Outline)> = BTreeMap::new();
    for outline in candidates {
        let key = format!(
            "{}|{:.3}|{:?}",
            outline.color.0, outline.width, outline.dash
        );
        let entry = counts.entry(key).or_insert((0, outline.clone()));
        entry.0 = entry.0.saturating_add(1);
    }
    counts
        .into_values()
        .max_by_key(|(count, _)| *count)
        .map(|(_, outline)| outline)
}

// ── Chart import (c:chart cached values only, never embedded xlsx) ──────────

const SUPPORTED_CHART_ELEMENTS: &[&str] = &["barChart", "lineChart", "pieChart", "doughnutChart"];

const UNSUPPORTED_CHART_ELEMENTS: &[(&str, &str)] = &[
    ("bar3DChart", "3D bar chart"),
    ("line3DChart", "3D line chart"),
    ("pie3DChart", "3D pie chart"),
    ("areaChart", "area chart"),
    ("area3DChart", "3D area chart"),
    ("scatterChart", "scatter chart"),
    ("bubbleChart", "bubble chart"),
    ("radarChart", "radar chart"),
    ("surfaceChart", "surface chart"),
    ("surface3DChart", "3D surface chart"),
    ("stockChart", "stock chart"),
    ("ofPieChart", "pie-of-pie or bar-of-pie chart"),
];

/// Import one `p:graphicFrame` holding a `<c:chart>` element by reading cached
/// values from its referenced chart XML part. Never reads `c:externalData` or
/// embedded Excel workbooks.
pub(crate) fn process_chart(
    frame_node: &XmlNode,
    chart_el: &XmlNode,
    transform: GroupTransform,
    cx: &mut SlideContext<'_, '_>,
) {
    let raw_name = frame_node
        .child("nvGraphicFramePr")
        .and_then(|nv| nv.child("cNvPr"))
        .and_then(|c| c.attr("name"))
        .unwrap_or("")
        .trim();
    let fallback_name = format!("Chart {}", cx.tracker.chart_count.saturating_add(1));
    let chart_name = if raw_name.is_empty() {
        fallback_name.as_str()
    } else {
        raw_name
    };

    let skip = |cx: &mut SlideContext<'_, '_>, reason: &str| {
        cx.tracker
            .report_chart(format!("Chart '{chart_name}' skipped: {reason}"));
    };

    // 1. Resolve chart XML part safely (never follow external or unsafe paths).
    let Some(root) = load_chart_root(chart_el, cx, chart_name) else {
        return;
    };

    // 2. Extract graphic frame geometry.
    let Some(xfrm) = frame_node.child("xfrm") else {
        skip(cx, "missing chart position");
        return;
    };
    let (Some(off), Some(ext)) = (xfrm.child("off"), xfrm.child("ext")) else {
        skip(cx, "missing chart position");
        return;
    };
    let (Some(x), Some(y), Some(w), Some(h)) = (
        off.attr("x").and_then(parse_emu_offset),
        off.attr("y").and_then(parse_emu_offset),
        ext.attr("cx").and_then(parse_emu),
        ext.attr("cy").and_then(parse_emu),
    ) else {
        skip(cx, "invalid chart geometry");
        return;
    };
    let own_rotation = xfrm_rotation(Some(xfrm));
    let (own_flip_h, own_flip_v) = xfrm_flips(Some(xfrm));
    let (root_x, root_y, root_w, root_h) = transform.apply(x, y, w, h);
    let frame = clamp_object_frame(
        cx.layout.to_slide_px(root_x, root_y, root_w, root_h),
        cx.tracker,
    );

    // 3. Inspect <c:plotArea> for chart type(s).
    let chart_node = root
        .child("chart")
        .or_else(|| (root.name == "chart").then_some(&root));
    let Some(chart_node) = chart_node else {
        skip(cx, "unreadable chart data");
        return;
    };
    let Some(plot_area) = chart_node.child("plotArea") else {
        skip(cx, "unreadable chart data");
        return;
    };

    let Some((plot_node, chart_kind)) = classify_chart_kind(plot_area, cx, chart_name) else {
        return;
    };

    // 4. Title & legend.
    let title = chart_node
        .child("title")
        .and_then(extract_chart_title_text)
        .map(|s| truncate_utf8_bytes(&s, CHART_MAX_LABEL_BYTES))
        .filter(|s| !s.is_empty());

    let legend = match chart_node.child("legend") {
        None => ChartLegendPosition::None,
        Some(legend_node) => match legend_node
            .child("legendPos")
            .and_then(|p| p.attr("val"))
            .unwrap_or("r")
        {
            "b" => ChartLegendPosition::Bottom,
            "t" | "tr" => ChartLegendPosition::Top,
            "l" => ChartLegendPosition::Left,
            _ => ChartLegendPosition::Right,
        },
    };

    let date1904 = root.child("date1904").is_some_and(chart_bool_val);

    // 5. Axes: titles, number format, scaling bounds.
    let date_ax = plot_area.child("dateAx");
    let cat_ax = plot_area.child("catAx").or(date_ax);
    let val_ax = plot_area.child("valAx");

    let date_ax_num_fmt_node = cat_ax
        .and_then(|ax| ax.child("numFmt"))
        .or_else(|| date_ax.and_then(|ax| ax.child("numFmt")));
    let date_ax_source_unlinked = date_ax_num_fmt_node
        .and_then(|n| n.attr("sourceLinked"))
        .is_some_and(|v| v == "0" || v == "false");
    let date_ax_format_code = date_ax_num_fmt_node
        .and_then(|n| n.attr("formatCode"))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let category_axis_title = if chart_kind.is_pie_like() {
        None
    } else {
        cat_ax
            .and_then(|ax| ax.child("title"))
            .and_then(extract_chart_title_text)
            .map(|s| truncate_utf8_bytes(&s, CHART_MAX_LABEL_BYTES))
            .filter(|s| !s.is_empty())
    };
    let value_axis_title = if chart_kind.is_pie_like() {
        None
    } else {
        val_ax
            .and_then(|ax| ax.child("title"))
            .and_then(extract_chart_title_text)
            .map(|s| truncate_utf8_bytes(&s, CHART_MAX_LABEL_BYTES))
            .filter(|s| !s.is_empty())
    };

    let (mut min, mut max) = if chart_kind.is_pie_like() {
        (None, None)
    } else {
        val_ax
            .and_then(|ax| ax.child("scaling"))
            .map(parse_chart_scaling_bounds)
            .unwrap_or((None, None))
    };

    let val_ax_num_fmt_node = val_ax.and_then(|ax| ax.child("numFmt"));
    let val_ax_source_unlinked = val_ax_num_fmt_node
        .and_then(|n| n.attr("sourceLinked"))
        .is_some_and(|v| v == "0" || v == "false");
    let val_ax_format_code = val_ax_num_fmt_node
        .and_then(|n| n.attr("formatCode"))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // 6. Collect series sorted by <c:order/@val>.
    let mut ser_entries: Vec<(usize, usize, &XmlNode)> = plot_node
        .children_named("ser")
        .enumerate()
        .map(|(dom_idx, ser)| {
            let order = ser
                .child("order")
                .and_then(|o| o.attr("val"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(dom_idx);
            (order, dom_idx, ser)
        })
        .collect();
    ser_entries.sort_by_key(|(order, dom_idx, _)| (*order, *dom_idx));

    if ser_entries.is_empty() {
        skip(cx, "no cached data");
        return;
    }

    let truncated_series = ser_entries.len() > CHART_MAX_SERIES;
    ser_entries.truncate(CHART_MAX_SERIES);

    // 7. Categories (from first series with <c:cat>, expanding to max ptCount or value count).
    let Some((categories, truncated_categories)) = collect_chart_categories(
        &ser_entries,
        date_ax.is_some(),
        date_ax_format_code,
        date_ax_source_unlinked,
        date1904,
    ) else {
        skip(cx, "no cached data");
        return;
    };
    let num_categories = categories.len();

    // 8. Parse series values, format codes, value labels, and colours.
    let (series, mut show_values, chart_fmt, scaled_values, common_scale) = parse_chart_series_list(
        &ser_entries,
        num_categories,
        chart_kind,
        val_ax_format_code,
        val_ax_source_unlinked,
        date1904,
        cx.theme,
    );
    if let Some(scale) = common_scale
        && scale > 0
    {
        if let Some(lo) = min {
            min = scale_down_by_thousands(lo, scale);
        }
        if let Some(hi) = max {
            max = scale_down_by_thousands(hi, scale);
        }
    }
    if min.is_some_and(|v| !v.is_finite() || v.abs() > CHART_MAX_AXIS_BOUND) {
        min = None;
    }
    if max.is_some_and(|v| !v.is_finite() || v.abs() > CHART_MAX_AXIS_BOUND) {
        max = None;
    }
    if matches!((min, max), (Some(lo), Some(hi)) if lo >= hi) {
        min = None;
        max = None;
    }
    if plot_node
        .child("dLbls")
        .and_then(|d| d.child("showVal"))
        .is_some_and(chart_bool_val)
    {
        show_values = true;
    }

    if series.is_empty() || categories.is_empty() {
        skip(cx, "no cached data");
        return;
    }

    let (number_format, prefix, suffix, _) = chart_fmt
        .or_else(|| val_ax_format_code.map(parse_ooxml_num_fmt))
        .unwrap_or((ChartNumberFormat::Auto, None, None, 0));

    if scaled_values {
        cx.tracker.report_chart(format!(
            "Chart '{chart_name}' values were scaled as shown in PowerPoint."
        ));
    }

    if truncated_series || truncated_categories {
        let mut parts = Vec::new();
        if truncated_series {
            parts.push(format!("series trimmed to {CHART_MAX_SERIES}"));
        }
        if truncated_categories {
            parts.push(format!("categories trimmed to {CHART_MAX_CATEGORIES}"));
        }
        cx.tracker.report_chart(format!(
            "Chart '{chart_name}' partly imported: {}",
            parts.join(", ")
        ));
    }

    cx.tracker.chart_count = cx.tracker.chart_count.saturating_add(1);
    let id = format!("chart{}", cx.tracker.chart_count);
    let obj_name = if raw_name.is_empty() {
        format!("Chart {}", cx.tracker.chart_count)
    } else {
        raw_name.to_owned()
    };

    cx.objects.push(Object {
        former_group: None,
        place: None,
        button_set: None,
        id,
        name: obj_name,
        kind: ObjectKind::Chart {
            chart_kind,
            title,
            categories,
            series,
            legend,
            category_axis_title,
            value_axis_title,
            show_values,
            patterns: false,
            number_format,
            prefix,
            suffix,
            min,
            max,
            font: None,
            text_size: None,
            text_color: None,
            background: None,
        },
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
        description: None,
        group: None,
        panel: None,
        rotation: normalized_pptx_rotation(transform.rotation + own_rotation),
        flip_h: transform.flip_h ^ own_flip_h,
        flip_v: transform.flip_v ^ own_flip_v,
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

fn load_chart_root(
    chart_el: &XmlNode,
    cx: &mut SlideContext<'_, '_>,
    chart_name: &str,
) -> Option<XmlNode> {
    let skip = |cx: &mut SlideContext<'_, '_>, reason: &str| {
        cx.tracker
            .report_chart(format!("Chart '{chart_name}' skipped: {reason}"));
    };
    let Some(r_id) = chart_el.attr("r:id").or_else(|| chart_el.attr("id")) else {
        skip(cx, "unreadable chart data");
        return None;
    };
    let Some(rel) = cx.slide_rels.get(r_id) else {
        skip(cx, "unreadable chart data");
        return None;
    };
    if rel.is_external {
        skip(cx, "external chart target");
        return None;
    }
    let Some(target) = rel.target.as_deref() else {
        skip(cx, "unreadable chart data");
        return None;
    };
    if !is_safe_relative_path(target) {
        skip(cx, "unsafe chart target");
        return None;
    }
    let bytes = match cx.entries.get_checked(target) {
        Ok(Some(b)) => b,
        _ => {
            skip(cx, "unreadable chart data");
            return None;
        }
    };
    let Ok(xml_str) = std::str::from_utf8(&bytes) else {
        skip(cx, "unreadable chart data");
        return None;
    };
    match parse_xml_tree(xml_str, target, cx.limits.max_xml_depth) {
        Ok(root) => Some(root),
        Err(_) => {
            skip(cx, "unreadable chart data");
            None
        }
    }
}

fn classify_chart_kind<'a>(
    plot_area: &'a XmlNode,
    cx: &mut SlideContext<'_, '_>,
    chart_name: &str,
) -> Option<(&'a XmlNode, ChartKind)> {
    let skip = |cx: &mut SlideContext<'_, '_>, reason: &str| {
        cx.tracker
            .report_chart(format!("Chart '{chart_name}' skipped: {reason}"));
    };
    let chart_type_nodes: Vec<&XmlNode> = plot_area
        .children
        .iter()
        .filter(|child| {
            SUPPORTED_CHART_ELEMENTS.contains(&child.name.as_str())
                || UNSUPPORTED_CHART_ELEMENTS
                    .iter()
                    .any(|(tag, _)| *tag == child.name.as_str())
        })
        .collect();
    if chart_type_nodes.len() > 1 {
        skip(cx, "combined chart");
        return None;
    }
    let Some(plot_node) = chart_type_nodes.first().copied() else {
        skip(cx, "unsupported chart type");
        return None;
    };
    if let Some((_, label)) = UNSUPPORTED_CHART_ELEMENTS
        .iter()
        .find(|(tag, _)| *tag == plot_node.name.as_str())
    {
        skip(cx, label);
        return None;
    }
    let chart_kind = match plot_node.name.as_str() {
        "barChart" => {
            let is_horizontal = plot_node
                .child("barDir")
                .and_then(|n| n.attr("val"))
                .is_some_and(|v| v == "bar");
            let grouping = plot_node
                .child("grouping")
                .and_then(|n| n.attr("val"))
                .unwrap_or("clustered");
            match (is_horizontal, grouping) {
                (false, "stacked") => ChartKind::ColumnStacked,
                (true, "stacked") => ChartKind::BarStacked,
                (_, "percentStacked") => {
                    skip(cx, "100% stacked chart");
                    return None;
                }
                (false, _) => ChartKind::Column,
                (true, _) => ChartKind::Bar,
            }
        }
        "lineChart" => {
            let grouping = plot_node
                .child("grouping")
                .and_then(|n| n.attr("val"))
                .unwrap_or("standard");
            match grouping {
                "stacked" | "percentStacked" => {
                    skip(cx, "stacked line chart");
                    return None;
                }
                _ => ChartKind::Line,
            }
        }
        "pieChart" => ChartKind::Pie,
        "doughnutChart" => ChartKind::Doughnut,
        _ => {
            skip(cx, "unsupported chart type");
            return None;
        }
    };
    Some((plot_node, chart_kind))
}

type ChartNumberSpec = (ChartNumberFormat, Option<String>, Option<String>, u32);

fn scale_down_by_thousands(value: f64, scale_commas: u32) -> Option<f64> {
    let mut scaled = value;
    for _ in 0..scale_commas.min(110) {
        scaled /= 1000.0;
    }
    scaled.is_finite().then_some(scaled)
}

fn collect_chart_categories(
    ser_entries: &[(usize, usize, &XmlNode)],
    is_date_axis: bool,
    date_ax_format_code: Option<&str>,
    date_ax_source_unlinked: bool,
    date1904: bool,
) -> Option<(Vec<String>, bool)> {
    let mut raw_categories: Option<Vec<String>> = None;
    let mut max_pt_count: usize = 0;
    for (_, _, ser) in ser_entries {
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
        .map(|s| truncate_utf8_bytes(&s, CHART_MAX_LABEL_BYTES))
        .collect();
    Some((categories, truncated))
}

fn parse_chart_series_list(
    ser_entries: &[(usize, usize, &XmlNode)],
    num_categories: usize,
    chart_kind: ChartKind,
    val_ax_format_code: Option<&str>,
    val_ax_source_unlinked: bool,
    date1904: bool,
    theme: &ThemePalette,
) -> (
    Vec<ChartSeries>,
    bool,
    Option<ChartNumberSpec>,
    bool,
    Option<u32>,
) {
    let mut show_values = false;
    let mut chart_fmt: Option<ChartNumberSpec> = None;
    let mut any_scaled = false;
    let mut common_scale: Option<u32> = None;
    let mut mixed_scale = false;
    let mut series: Vec<ChartSeries> = Vec::with_capacity(ser_entries.len());
    for (ser_idx, (_, _, ser)) in ser_entries.iter().enumerate() {
        if ser
            .child("dLbls")
            .and_then(|d| d.child("showVal"))
            .is_some_and(chart_bool_val)
        {
            show_values = true;
        }
        let name = extract_chart_series_name(ser, date1904)
            .map(|s| truncate_utf8_bytes(&s, CHART_MAX_LABEL_BYTES))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Series {}", ser_idx.saturating_add(1)));
        let (mut values, cache_format_code) = ser
            .child("val")
            .map(|v| extract_chart_values(v, num_categories))
            .unwrap_or_else(|| (vec![None; num_categories], None));
        values.resize(num_categories, None);

        let chosen_code = if val_ax_source_unlinked {
            val_ax_format_code.or(cache_format_code.as_deref())
        } else {
            cache_format_code
                .as_deref()
                .filter(|c| !c.eq_ignore_ascii_case("General"))
                .or(val_ax_format_code)
        };
        let parsed_fmt = chosen_code.map(parse_ooxml_num_fmt).unwrap_or((
            ChartNumberFormat::Auto,
            None,
            None,
            0,
        ));
        let scale_commas = parsed_fmt.3;
        if scale_commas > 0 {
            any_scaled = true;
            for slot in &mut values {
                if let Some(v) = *slot {
                    *slot = scale_down_by_thousands(v, scale_commas);
                }
            }
        }
        if !mixed_scale {
            match common_scale {
                None => common_scale = Some(scale_commas),
                Some(prev) if prev != scale_commas => {
                    mixed_scale = true;
                    common_scale = None;
                }
                _ => {}
            }
        }
        if parsed_fmt.0 == ChartNumberFormat::Percent {
            for slot in &mut values {
                if let Some(v) = *slot {
                    let scaled = v * 100.0;
                    *slot = scaled.is_finite().then_some(scaled);
                }
            }
        }
        if chart_fmt.is_none() && chosen_code.is_some() {
            chart_fmt = Some(parsed_fmt);
        }
        let color = extract_chart_series_color(ser, chart_kind, ser_idx, theme);
        let point_colors = if chart_kind.is_pie_like() {
            extract_chart_point_colors(ser, num_categories, theme)
        } else {
            Vec::new()
        };
        series.push(ChartSeries {
            name,
            values,
            color,
            point_colors,
        });
    }
    (series, show_values, chart_fmt, any_scaled, common_scale)
}

fn chart_bool_val(node: &XmlNode) -> bool {
    node.attr("val")
        .is_none_or(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("").to_owned()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn extract_chart_title_text(title_node: &XmlNode) -> Option<String> {
    let tx = title_node.child("tx")?;
    if let Some(rich) = tx.child("rich") {
        let mut lines = Vec::new();
        for para in rich.children_named("p") {
            let mut line = String::new();
            collect_drawing_text(para, &mut line);
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_owned());
            }
        }
        let joined = lines.join(" ");
        return (!joined.trim().is_empty()).then_some(joined);
    }
    if let Some(cache) = tx.child("strRef").and_then(|r| r.child("strCache")) {
        return first_cache_point_text(cache);
    }
    tx.child("v")
        .map(|v| v.text.trim().to_owned())
        .filter(|s| !s.is_empty())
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
    pt.child("v")
        .map(|v| v.text.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn extract_chart_series_name(ser: &XmlNode, date1904: bool) -> Option<String> {
    let tx = ser.child("tx")?;
    if let Some(cache) = tx.child("strRef").and_then(|r| r.child("strCache"))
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
    tx.child("v")
        .map(|v| v.text.trim().to_owned())
        .filter(|s| !s.is_empty())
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
        let mut parts: Vec<Vec<String>> = vec![Vec::new(); len];
        for lvl in multi.children_named("lvl") {
            for pt in lvl.children_named("pt") {
                let Some(idx) = parse_chart_pt_idx(pt) else {
                    continue;
                };
                if let Some(slot) = parts.get_mut(idx)
                    && let Some(v) = pt.child("v")
                {
                    let trimmed = v.text.trim();
                    if !trimmed.is_empty() {
                        slot.push(trimmed.to_owned());
                    }
                }
            }
        }
        return parts.into_iter().map(|p| p.join(" ")).collect();
    }
    Vec::new()
}

fn chart_val_len(val_node: &XmlNode) -> usize {
    let Some(cache) = val_node
        .child("numRef")
        .and_then(|r| r.child("numCache"))
        .or_else(|| val_node.child("numLit"))
    else {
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
    let Some(cache) = val_node
        .child("numRef")
        .and_then(|r| r.child("numCache"))
        .or_else(|| val_node.child("numLit"))
    else {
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

fn parse_chart_scaling_bounds(scaling: &XmlNode) -> (Option<f64>, Option<f64>) {
    let parse_bound = |tag: &str| {
        scaling
            .child(tag)
            .and_then(|n| n.attr("val"))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    let min = parse_bound("min");
    let max = parse_bound("max");
    if let (Some(lo), Some(hi)) = (min, max)
        && lo >= hi
    {
        return (None, None);
    }
    (min, max)
}

fn theme_accent_color(theme: &ThemePalette, index: usize) -> Color {
    let slot = match index % 6 {
        0 => "accent1",
        1 => "accent2",
        2 => "accent3",
        3 => "accent4",
        4 => "accent5",
        _ => "accent6",
    };
    if let Some((r, g, b)) = theme.slot_rgb(slot) {
        Color(format!("#{r:02X}{g:02X}{b:02X}"))
    } else {
        chart_default_series_color(&Theme::default(), index)
    }
}

fn extract_chart_series_color(
    ser: &XmlNode,
    chart_kind: ChartKind,
    index: usize,
    theme: &ThemePalette,
) -> Color {
    if let Some(sp_pr) = ser.child("spPr") {
        let found = if chart_kind == ChartKind::Line {
            sp_pr
                .child("ln")
                .and_then(|ln| resolve_solid_fill(ln, theme))
                .or_else(|| resolve_solid_fill(sp_pr, theme))
        } else {
            resolve_solid_fill(sp_pr, theme).or_else(|| {
                sp_pr
                    .child("ln")
                    .and_then(|ln| resolve_solid_fill(ln, theme))
            })
        };
        if let Some(color) = found {
            return color;
        }
    }
    if chart_kind == ChartKind::Line
        && let Some(marker_color) = ser
            .child("marker")
            .and_then(|m| m.child("spPr"))
            .and_then(|sp| resolve_solid_fill(sp, theme))
    {
        return marker_color;
    }
    theme_accent_color(theme, index)
}

fn extract_chart_point_colors(
    ser: &XmlNode,
    num_categories: usize,
    theme: &ThemePalette,
) -> Vec<Color> {
    let mut colors: Vec<Color> = (0..num_categories)
        .map(|i| theme_accent_color(theme, i))
        .collect();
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
            && let Some(color) = resolve_solid_fill(sp_pr, theme)
        {
            *slot = color;
        }
    }
    colors
}

/// Parse an OOXML numeric `formatCode` into CourseCraft's
/// `(ChartNumberFormat, prefix, suffix, scale_commas)`. Currency signs and
/// quoted units are preserved verbatim as `prefix`/`suffix` (at most
/// `CHART_MAX_AFFIX_CHARS` chars each), never converted into another currency.
#[derive(Clone)]
enum NumFmtTok {
    Literal(String),
    Digit,
    Dot,
    Percent,
    Sep,
}

fn parse_ooxml_num_fmt(code: &str) -> ChartNumberSpec {
    let section = code.split(';').next().unwrap_or("").trim();
    if section.is_empty() || section.eq_ignore_ascii_case("General") {
        return (ChartNumberFormat::Auto, None, None, 0);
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
        return (fmt, None, None, 0);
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

    (fmt, prefix, suffix, scale_commas)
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
