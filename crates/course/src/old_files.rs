//! Reads what development builds before 0.22.0 saved: other names for the
//! completion rules, for the videos Next waits for and for charts.
//!
//! No such shape reads as a present one, so nothing here runs for a file that
//! reads as it is. See `docs/spec/course-model.md` › Files of earlier builds.

use std::borrow::Cow;

use serde_json::{Map, Value, json};

use crate::{CHART_MAX_CATEGORIES, CHART_MAX_SERIES, TextStyle};

/// The most gaps written out for series shorter than their chart, in one file. A
/// real course has a few hundred; without an end a small file could ask for
/// gigabytes of them. What is over it is an error of the course.
const MAX_GAPS: usize = 1_000_000;

/// Turn the old shapes anywhere in `value` (a course, a player preset, copied
/// slides or objects) into the present ones. Returns whether anything changed.
/// A shape that is only half old is left alone, for reading to refuse.
pub fn update_old_json(value: &mut Value) -> bool {
    let tracking = value
        .get_mut("tracking")
        .and_then(Value::as_object_mut)
        .is_some_and(update_tracking);
    let open_sans = value
        .get("fonts")
        .and_then(Value::as_array)
        .is_some_and(|fonts| {
            fonts.iter().any(|font| {
                font.get("family")
                    .and_then(Value::as_str)
                    .is_some_and(is_open_sans)
            })
        });
    let mut update = Update {
        open_sans,
        gaps: MAX_GAPS,
    };
    update.nested(value) || tracking
}

/// The present id of a translated text: chart words had other ids. Every other
/// id comes back as it is.
#[must_use]
pub fn present_text_id(id: &str) -> Cow<'_, str> {
    let present = || {
        let (rest, index) = id.rsplit_once('/')?;
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (object, field) = if let Some(object) = rest.strip_suffix("/chart/category") {
            (object, format!("categories/{index}"))
        } else {
            let object = rest.strip_suffix("/chart/series")?;
            (object, format!("series/{index}/name"))
        };
        object
            .contains("/object/")
            .then(|| format!("{object}/{field}"))
    };
    present().map_or(Cow::Borrowed(id), Cow::Owned)
}

fn is_open_sans(name: &str) -> bool {
    name.trim().eq_ignore_ascii_case("Open Sans")
}

struct Update {
    /// The course holds a font named Open Sans. Without one the name stands for
    /// the font of the theme.
    open_sans: bool,
    /// How many more gaps may be written out.
    gaps: usize,
}

impl Update {
    /// The parts that stand at any depth: Next, charts and the ids of translated
    /// texts. JSON text nests at most 128 deep, so this ends.
    fn nested(&mut self, value: &mut Value) -> bool {
        let mut changed = false;
        match value {
            Value::Array(items) => {
                for item in items {
                    changed |= self.nested(item);
                }
            }
            Value::Object(map) => {
                if let Some(rule) = map.get_mut("next_requires")
                    && *rule == json!({ "kind": "media_ends" })
                {
                    *rule = json!({ "kind": "videos_watched" });
                    changed = true;
                }
                if let Some(texts) = map.get_mut("texts").and_then(Value::as_object_mut) {
                    changed |= update_text_ids(texts);
                }
                if is_old_chart(map) {
                    self.chart(map);
                    changed = true;
                }
                for item in map.values_mut() {
                    changed |= self.nested(item);
                }
            }
            _ => {}
        }
        changed
    }

    /// Every field the old chart had, under its present name. Values of a wrong
    /// type stay, for reading to refuse.
    fn chart(&mut self, chart: &mut Map<String, Value>) {
        let kind = chart.remove("chart").unwrap_or_default();
        let pie = kind == "pie";
        chart.insert("chart_kind".to_owned(), kind);
        if chart.get("title").is_some_and(|title| title == "") {
            chart.remove("title");
        }
        let style = match chart.remove("style") {
            Some(Value::Object(style)) => style,
            _ => Map::new(),
        };
        self.chart_text(chart, style);
        chart_labels(chart, pie);

        let categories = chart
            .entry("categories")
            .or_insert_with(|| json!([]))
            .as_array()
            .map_or(0, Vec::len);
        // One series that is no pie had no legend, whatever was chosen. A pie without
        // one wrote the names on its slices; now only a legend holds them.
        let several = chart
            .get("series")
            .and_then(Value::as_array)
            .is_some_and(|series| series.len() > 1);
        let no_legend = chart.get("legend").is_some_and(|legend| legend == "none");
        if pie && no_legend {
            chart.remove("legend");
        } else if !pie && !several && chart.get("legend").is_none_or(Value::is_string) {
            chart.insert("legend".to_owned(), json!("none"));
        }
        let series = chart.entry("series").or_insert_with(|| json!([]));
        for (index, series) in series.as_array_mut().into_iter().flatten().enumerate() {
            let Some(series) = series.as_object_mut() else {
                continue;
            };
            series.entry("name").or_insert_with(|| json!(""));
            let values = series.entry("values").or_insert_with(|| json!([]));
            // A value missing at the end was a gap.
            if let Some(values) = values.as_array_mut()
                && index < CHART_MAX_SERIES
                && categories <= CHART_MAX_CATEGORIES
            {
                let gaps = categories.saturating_sub(values.len()).min(self.gaps);
                self.gaps = self.gaps.saturating_sub(gaps);
                values.extend(std::iter::repeat_n(Value::Null, gaps));
            }
            // The slices of a pie had automatic colours whatever the series had.
            if pie && index == 0 && series.contains_key("color") {
                let slices = categories.min(CHART_MAX_CATEGORIES).min(self.gaps);
                self.gaps = self.gaps.saturating_sub(slices);
                series.insert("point_colors".to_owned(), json!(vec![Value::Null; slices]));
            }
        }
    }

    /// The font, size and colour of the words. The rest of the old style was never
    /// drawn in a chart.
    fn chart_text(&self, chart: &mut Map<String, Value>, mut style: Map<String, Value>) {
        let default = TextStyle::default();
        if let Some(font) = style.remove("font")
            && (self.open_sans || !font.as_str().is_some_and(is_open_sans))
        {
            chart.insert("font".to_owned(), font);
        }
        let size = style.remove("size").unwrap_or_else(|| json!(default.size));
        chart.insert("text_size".to_owned(), size);
        let color = style
            .remove("color")
            .unwrap_or_else(|| json!(default.color));
        chart.insert("text_color".to_owned(), color);
        // A weight the author chose goes before `bold`.
        let bold = style.get("weight").and_then(Value::as_f64).map_or_else(
            || style.get("bold") == Some(&json!(true)),
            |weight| weight >= 550.0,
        );
        for (field, on) in [
            ("bold", bold),
            ("italic", style.get("italic") == Some(&json!(true))),
        ] {
            if on {
                chart.insert(field.to_owned(), json!(true));
            }
        }
    }
}

/// What stands beside the bars, points and slices. A present pie writes the share
/// of each slice unless it is told otherwise; an old one wrote only what was asked.
fn chart_labels(chart: &mut Map<String, Value>, pie: bool) {
    let labels = match chart.get("labels") {
        None => "none",
        Some(Value::String(labels)) => labels.as_str(),
        Some(_) => return,
    };
    let (values, slices) = match (labels, pie) {
        ("none", false) => (false, None),
        ("none", true) => (false, Some("none")),
        ("value", true) => (true, Some("value")),
        ("percent", true) => (false, None),
        ("value" | "percent", false) => (true, None),
        // Not a value of the old format: reading refuses it.
        _ => return,
    };
    chart.remove("labels");
    if values {
        chart.insert("show_values".to_owned(), json!(true));
    }
    if let Some(slices) = slices {
        chart.insert("slice_labels".to_owned(), json!(slices));
    }
}

/// A chart of the earlier format: its type is in `chart`, now in `chart_kind`.
fn is_old_chart(object: &Map<String, Value>) -> bool {
    object.get("type").is_some_and(|kind| kind == "chart")
        && object.get("chart").is_some_and(Value::is_string)
        && !object.contains_key("chart_kind")
        && object.get("style").is_none_or(Value::is_object)
}

/// `rule` is now `mode`, and `variable` a condition where it was the name of a
/// true/false variable.
fn update_tracking(tracking: &mut Map<String, Value>) -> bool {
    let mut changed = false;
    if !tracking.contains_key("mode")
        && let Some(rule) = tracking.remove("rule")
    {
        tracking.insert("mode".to_owned(), rule);
        changed = true;
    }
    if let Some(variable) = tracking.get_mut("variable")
        && let Value::String(name) = variable
    {
        *variable = json!({ "compare": { "variable": name, "op": "eq", "value": true } });
        changed = true;
    }
    changed
}

/// Move translations to the present ids. One that is there already stays.
fn update_text_ids(texts: &mut Map<String, Value>) -> bool {
    let moved: Vec<(String, String)> = texts
        .keys()
        .filter_map(|id| match present_text_id(id) {
            Cow::Owned(present) => Some((id.clone(), present)),
            Cow::Borrowed(_) => None,
        })
        .collect();
    for (old, present) in &moved {
        if let Some(text) = texts.remove(old) {
            texts.entry(present.clone()).or_insert(text);
        }
    }
    !moved.is_empty()
}

/// Rewrite legacy chart translation keys in loaded `Course::languages` even when
/// the rest of the course already parsed in the present format.
pub(crate) fn update_course_language_text_ids(languages: &mut [crate::CourseLanguage]) {
    for language in languages {
        let moved: Vec<(String, String)> = language
            .texts
            .keys()
            .filter_map(|id| match present_text_id(id) {
                Cow::Owned(present) => Some((id.clone(), present)),
                Cow::Borrowed(_) => None,
            })
            .collect();
        for (old, present) in moved {
            if let Some(entry) = language.texts.remove(&old) {
                language.texts.entry(present).or_insert(entry);
            }
        }
    }
}
