//! The files that pasted triggers open. Resources are numbered in each course, so an id says
//! nothing outside the course it was copied from: a payload brings its resources along, and
//! each one is found again here by its file.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{Course, Resource, ResourceTarget, is_safe_media_path};
use serde_json::Value as Json;

use super::{bad, fresh_id, opt, text};
use crate::Result;

/// Most resources read from one payload.
const MAX_PASTED_RESOURCES: usize = 1000;

/// The id that `resource.add` gives the next resource of a course that has these.
#[must_use]
pub fn fresh_resource_id(resources: &[Resource]) -> String {
    fresh_id("resource", resources.iter().map(|r| r.id.as_str()))
}

/// `p` with every trigger that opens a file pointed at this course's resource for that file.
/// The `resources` of the payload say what its ids stand for; without them the ids are this
/// course's. A file the course does not list is added when `add` is set. A trigger whose file
/// is not found then names no resource, so the paste leaves it out.
///
/// # Errors
/// `resources` cannot be read, or holds too much.
pub(super) fn with_files_here<'a>(
    cmd: &str,
    p: &'a Json,
    course: &mut Course,
    add: bool,
) -> Result<Cow<'a, Json>> {
    let Some(given) = opt::<Vec<Resource>>(cmd, p, "resources")? else {
        return Ok(Cow::Borrowed(p));
    };
    if given.len() > MAX_PASTED_RESOURCES {
        return Err(bad(cmd, "`resources` holds too many files"));
    }
    let mut wanted = BTreeSet::new();
    collect(p, &mut wanted);
    if wanted.is_empty() {
        return Ok(Cow::Borrowed(p));
    }
    let mut here: BTreeMap<String, String> = BTreeMap::new();
    for id in wanted {
        let Some(resource) = given.iter().find(|r| r.id == id) else {
            continue;
        };
        let found = match held_here(course, resource) {
            Some(found) => Some(found),
            None if add => bring(cmd, course, resource)?,
            None => None,
        };
        if let Some(found) = found {
            here.insert(id, found);
        }
    }
    let nothing = fresh_resource_id(&course.resources);
    let mut changed = p.clone();
    rewrite(&mut changed, &here, &nothing);
    Ok(Cow::Owned(changed))
}

/// This course's resource for the file of `resource`: the one with the same id when it has
/// that file, else the first that has.
fn held_here(course: &Course, resource: &Resource) -> Option<String> {
    if !matches!(resource.target, ResourceTarget::File { .. }) {
        return None;
    }
    let mut same = course
        .resources
        .iter()
        .filter(|r| r.target == resource.target)
        .map(|r| r.id.as_str());
    let first = same.next()?;
    let same_id = first == resource.id || same.any(|id| id == resource.id);
    let id = if same_id { resource.id.as_str() } else { first };
    Some(id.to_owned())
}

/// Add `resource` to the course under an id of its own.
fn bring(cmd: &str, course: &mut Course, resource: &Resource) -> Result<Option<String>> {
    let ResourceTarget::File { src } = &resource.target else {
        return Ok(None);
    };
    if !is_safe_media_path(src) {
        return Ok(None);
    }
    let title = text(cmd, resource.title.clone(), "resources.title")?;
    let id = fresh_resource_id(&course.resources);
    course.resources.push(Resource {
        id: id.clone(),
        title,
        target: resource.target.clone(),
    });
    Ok(Some(id))
}

/// Whether `map` is an action that opens a file.
fn opens_file(map: &serde_json::Map<String, Json>) -> bool {
    map.get("action").and_then(Json::as_str) == Some("open_file")
}

/// The ids of the resources that the triggers anywhere in `value` open.
fn collect(value: &Json, out: &mut BTreeSet<String>) {
    match value {
        Json::Array(items) => items.iter().for_each(|item| collect(item, out)),
        Json::Object(map) => {
            if opens_file(map)
                && let Some(id) = map.get("resource").and_then(Json::as_str)
            {
                out.insert(id.to_owned());
            }
            map.values().for_each(|item| collect(item, out));
        }
        _ => {}
    }
}

/// Write the ids `here` gives into those triggers, and `nothing` where it gives none.
fn rewrite(value: &mut Json, here: &BTreeMap<String, String>, nothing: &str) {
    match value {
        Json::Array(items) => {
            for item in items {
                rewrite(item, here, nothing);
            }
        }
        Json::Object(map) => {
            if opens_file(map)
                && let Some(Json::String(id)) = map.get_mut("resource")
            {
                *id = here
                    .get(id.as_str())
                    .map_or(nothing, String::as_str)
                    .to_owned();
            }
            for item in map.values_mut() {
                rewrite(item, here, nothing);
            }
        }
        _ => {}
    }
}
