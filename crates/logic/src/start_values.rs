//! The values variables start with (`docs/spec/triggers.md` › Variables).

use std::collections::BTreeMap;

use coursecraft_course::{Course, Value};

use crate::run::{random_whole, seed_for};

/// Every variable's start value for a play with `draw_seed`: its `value`, or a whole number
/// picked from its `random_start`. The pick depends only on the seed and the variable's name.
pub(crate) fn start_values(course: &Course, draw_seed: u32) -> BTreeMap<String, Value> {
    course
        .variables
        .iter()
        .map(|v| {
            let picked = match (&v.value, v.random_start.and_then(|r| r.whole_bounds())) {
                (Value::Number(_), Some((lo, hi))) => Some(Value::Number(random_whole(
                    seed_for(&v.name, draw_seed),
                    lo,
                    hi,
                ))),
                _ => None,
            };
            (v.name.clone(), picked.unwrap_or_else(|| v.value.clone()))
        })
        .collect()
}
