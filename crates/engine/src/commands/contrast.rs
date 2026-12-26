//! Readable colours for text that is hard to read.

use coursecraft_course::{ContrastFix, fix_contrast, parse_color};
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, opt};
use crate::{Result, Session};

/// `course.fix_contrast {fixes?}`: give text that is hard to read on a known background a new
/// colour, course-wide, in one undo step. Each fix names a pair the accessibility check finds
/// (`text` on `background`) and the `color` to write there; without `fixes` every pair gets
/// its nearest readable shade. Returns how many texts changed and the pairs still left.
pub(super) fn course_fix_contrast(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "course.fix_contrast";
    let before = super::pack::pack_masters(&s.course);
    let was_valid = s.is_playable();
    let fixes: Vec<ContrastFix> = match opt(C, p, "fixes")? {
        Some(fixes) => fixes,
        None => s
            .course
            .contrast_pairs()
            .into_iter()
            .map(|pair| ContrastFix {
                text: pair.text,
                background: pair.background,
                color: pair.nearest,
            })
            .collect(),
    };
    for color in fixes
        .iter()
        .flat_map(|fix| [&fix.text, &fix.background, &fix.color])
    {
        if parse_color(color).is_none() {
            return Err(bad(
                C,
                format!("{:?} is not a colour such as #2F6FEB", color.0),
            ));
        }
    }
    let changed = fix_contrast(&mut s.course, &fixes);
    if changed == 0 {
        s.skip_undo = true;
    } else {
        super::pack::restamp_clean(&before, &mut s.course);
        keep_valid(s, was_valid)?;
    }
    Ok(json!({ "changed": changed, "left": s.course.contrast_pairs() }))
}
