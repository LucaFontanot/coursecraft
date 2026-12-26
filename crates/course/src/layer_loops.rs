//! Warns about layers that keep opening and closing each other: a trigger on
//! `layer_shown` or `layer_hidden` whose action leads back to the same event.

use std::collections::HashSet;

use crate::logic_guard::push_warning;
use crate::{Action, Event, Issue, Slide};

/// A layer that was shown (`true`) or hidden (`false`).
type Change<'a> = (&'a str, bool);

struct Edge<'a> {
    from: Change<'a>,
    to: Change<'a>,
    path: String,
}

/// The layer change a trigger without a condition always leads to.
fn change_of<'a>(action: &'a Action, owner: Option<&'a str>) -> Option<Change<'a>> {
    match action {
        Action::ShowLayer { layer, .. } => Some((layer.as_str(), true)),
        Action::HideLayer { layer: Some(layer) } => Some((layer.as_str(), false)),
        Action::HideLayer { layer: None } => owner.map(|layer| (layer, false)),
        _ => None,
    }
}

pub(crate) fn check_layer_loops(slide: &Slide, prefix: &str, issues: &mut Vec<Issue>) {
    let lists = std::iter::once((format!("{prefix}/triggers"), None, &slide.triggers)).chain(
        slide.layers.iter().enumerate().map(|(ly, layer)| {
            (
                format!("{prefix}/layers/{ly}/triggers"),
                Some(layer.id.as_str()),
                &layer.triggers,
            )
        }),
    );
    let mut edges: Vec<Edge<'_>> = Vec::new();
    for (list_path, owner, triggers) in lists {
        for (index, trigger) in triggers.iter().enumerate() {
            if trigger.disabled || trigger.condition.is_some() {
                continue;
            }
            let from = match &trigger.when {
                Event::LayerShown { layer } => (layer.as_str(), true),
                Event::LayerHidden { layer } => (layer.as_str(), false),
                _ => continue,
            };
            // Showing a layer that is already open does nothing, so it is no step.
            if let Some(to) = change_of(&trigger.action, owner)
                && to != from
            {
                edges.push(Edge {
                    from,
                    to,
                    path: format!("{list_path}/{index}"),
                });
            }
        }
    }
    let mut warned: HashSet<Change<'_>> = HashSet::new();
    for edge in &edges {
        if warned.contains(&edge.from) || !reaches(&edges, edge.to, edge.from) {
            continue;
        }
        warned.insert(edge.from);
        push_warning(
            issues,
            edge.path.clone(),
            format!(
                "Triggers that show and hide layers keep running each other: this one leads back \
                 to layer \"{}\". The player cuts such a loop off; add a condition so it can end.",
                edge.from.0
            ),
        );
    }
}

fn reaches<'a>(edges: &[Edge<'a>], start: Change<'a>, target: Change<'a>) -> bool {
    let mut seen: HashSet<Change<'a>> = HashSet::new();
    let mut stack = vec![start];
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        if seen.insert(node) {
            stack.extend(edges.iter().filter(|e| e.from == node).map(|e| e.to));
        }
    }
    false
}
