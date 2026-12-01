//! Stable slide identities and build identities.
//!
//! A slide's `id` is not a safe identity across versions of a course: the editor
//! gives a new slide the first free `slideN`, so a deleted slide's id can come back
//! on a different slide, and a fresh import renumbers everything. Saved learner
//! progress therefore names slides by [`Slide::effective_uid`], which survives
//! edits, and the player gives the course it loads a [`Course::build_id`] (a hash
//! of the package's `course.json` text) so it knows when saved progress came from
//! another build.
//!
//! Uids are 128-bit values written in the familiar UUID text form. They are
//! derived by hashing, not drawn at random, so they need no system randomness
//! (the engine also runs in wasm) and a course without stored uids always derives
//! the same ones.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::{Course, Slide};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a over `parts`, each followed by a separator byte so `["ab", "c"]` and
/// `["a", "bc"]` differ.
fn fnv1a(seed: u64, parts: &[&[u8]]) -> u64 {
    let mut hash = FNV_OFFSET ^ seed;
    for part in parts {
        for &byte in *part {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// A 128-bit identity derived from `parts`, as lowercase UUID text
/// (`xxxxxxxx-xxxx-8xxx-xxxx-xxxxxxxxxxxx`, version 8 "custom").
#[must_use]
pub fn stable_uid(parts: &[&[u8]]) -> String {
    let hi = fnv1a(0x9e37_79b9_7f4a_7c15, parts);
    let lo = fnv1a(0xc2b2_ae3d_27d4_eb4f, parts);
    // Version 8 in the version nibble, RFC 4122 variant in the variant bits.
    let hi = (hi & 0xffff_ffff_ffff_0fff) | 0x0000_0000_0000_8000;
    let lo = (lo & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xffff,
        hi & 0xffff,
        lo >> 48,
        lo & 0x0000_ffff_ffff_ffff
    )
}

/// Scene and bank slide ids and uids at one moment, from
/// [`Course::slide_identities`]: (id, stored uid, effective uid).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlideIdentities {
    slides: Vec<(String, String, String)>,
}

impl Slide {
    /// The slide's identity for saved progress: its stored `uid`, or one derived
    /// from the course id and slide id when none is stored (courses made before
    /// uids existed). The derived value is stable as long as both ids are.
    #[must_use]
    pub fn effective_uid<'a>(&'a self, course_id: &str) -> Cow<'a, str> {
        if self.uid.is_empty() {
            Cow::Owned(stable_uid(&[
                b"slide",
                course_id.as_bytes(),
                self.id.as_bytes(),
            ]))
        } else {
            Cow::Borrowed(self.uid.as_str())
        }
    }
}

impl Course {
    /// Every slide the player can reach: scene slides in play order, then bank
    /// slides. Masters and templates are never played and have no uid use.
    pub fn scene_and_bank_slides(&self) -> impl Iterator<Item = &Slide> {
        self.slides()
            .chain(self.banks.iter().flat_map(|bank| bank.slides.iter()))
    }

    /// The slide ids and uids [`Course::assign_new_slide_uids`] compares against:
    /// a cheap snapshot to take before a command runs.
    #[must_use]
    pub fn slide_identities(&self) -> SlideIdentities {
        SlideIdentities {
            slides: self
                .scene_and_bank_slides()
                .map(|s| {
                    (
                        s.id.clone(),
                        s.uid.clone(),
                        s.effective_uid(&self.id).into_owned(),
                    )
                })
                .collect(),
        }
    }

    /// Give every scene or bank slide that is new since `before` a fresh uid.
    ///
    /// A slide is new when its id was not a scene or bank slide id in `before`
    /// (added, duplicated, pasted, imported). A new slide keeps a stored uid only
    /// when that uid belonged to a slide that is gone after the command (a slide
    /// renamed or moved under a new id is still the same slide); otherwise it gets
    /// a fresh one, because a copy carries its source's. A fresh uid never equals
    /// the derived uid of a deleted slide that had the same id, and it differs
    /// from every uid already in the course. It is a pure function of the slides
    /// before and the course after, so the same commands always build the same
    /// course. Run it after every command, also inside a batch.
    pub fn assign_new_slide_uids(&mut self, before: &SlideIdentities) {
        let before_ids: BTreeSet<&str> = before.slides.iter().map(|s| s.0.as_str()).collect();
        let has_new = self
            .scene_and_bank_slides()
            .any(|s| !before_ids.contains(s.id.as_str()));
        if !has_new {
            return;
        }
        let mut taken: BTreeSet<String> = self
            .scene_and_bank_slides()
            .filter(|s| before_ids.contains(s.id.as_str()))
            .map(|s| s.effective_uid(&self.id).into_owned())
            .collect();
        // Stored uids of slides that are gone: a new slide carrying one of these is
        // that slide under a new id, not a copy.
        let after_ids: BTreeSet<&str> = self
            .scene_and_bank_slides()
            .map(|s| s.id.as_str())
            .collect();
        let mut vanished: BTreeSet<String> = before
            .slides
            .iter()
            .filter(|(id, uid, _)| !uid.is_empty() && !after_ids.contains(id.as_str()))
            .map(|(_, uid, _)| uid.clone())
            .collect();
        vanished.retain(|uid| !taken.contains(uid));
        // What the course looked like before: different histories give different uids.
        let mut history = FNV_OFFSET;
        for (id, _, effective) in &before.slides {
            history = fnv1a(history, &[id.as_bytes(), effective.as_bytes()]);
        }
        let history = history.to_le_bytes();
        let course_id = self.id.clone();
        for (place, slide) in self
            .scenes
            .iter_mut()
            .flat_map(|scene| scene.slides.iter_mut())
            .chain(
                self.banks
                    .iter_mut()
                    .flat_map(|bank| bank.slides.iter_mut()),
            )
            .enumerate()
        {
            if before_ids.contains(slide.id.as_str()) {
                continue;
            }
            if vanished.remove(&slide.uid) {
                taken.insert(slide.uid.clone());
                continue;
            }
            let content = serde_json::to_vec(&*slide).unwrap_or_default();
            let place = (place as u64).to_le_bytes();
            let mut salt: u64 = 0;
            loop {
                let salt_bytes = salt.to_le_bytes();
                let uid = stable_uid(&[
                    b"new-slide",
                    course_id.as_bytes(),
                    slide.id.as_bytes(),
                    &history,
                    &place,
                    &content,
                    &salt_bytes,
                ]);
                if taken.insert(uid.clone()) {
                    slide.uid = uid;
                    break;
                }
                salt = salt.wrapping_add(1);
            }
        }
    }

    /// A build id for the course text a package plays: the same text gives the
    /// same id, any change to it gives a new one. `extra` can separate builds of
    /// the same text.
    #[must_use]
    pub fn derive_build_id(course_json: &str, extra: &str) -> String {
        stable_uid(&[b"build", course_json.as_bytes(), extra.as_bytes()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn course(json: &str) -> Course {
        Course::from_json(json).expect("course")
    }

    const TWO: &str = r#"{ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "s", "title": "S", "slides": [
            { "id": "slide1", "title": "One" },
            { "id": "slide2", "title": "Two" } ] }] }"#;

    #[test]
    fn stable_uid_is_uuid_text_and_deterministic() {
        let a = stable_uid(&[b"x", b"y"]);
        assert_eq!(a, stable_uid(&[b"x", b"y"]));
        assert_ne!(a, stable_uid(&[b"xy"]));
        assert_eq!(a.len(), 36);
        assert_eq!(a.chars().nth(14), Some('8'));
        assert!(matches!(a.chars().nth(19), Some('8' | '9' | 'a' | 'b')));
    }

    #[test]
    fn derived_uid_depends_on_course_and_slide_id() {
        let c = course(TWO);
        let one = c.slide("slide1").expect("slide1");
        let two = c.slide("slide2").expect("slide2");
        assert_ne!(one.effective_uid("c"), two.effective_uid("c"));
        assert_ne!(one.effective_uid("c"), one.effective_uid("other"));
        // Nothing stored: the file stays as it was.
        assert!(!c.to_json().expect("json").contains("\"uid\""));
    }

    #[test]
    fn a_recreated_id_gets_a_new_uid_and_old_slides_keep_theirs() {
        let before = course(TWO);
        let old_two = before
            .slide("slide2")
            .expect("slide2")
            .effective_uid("c")
            .into_owned();
        let one_uid = before
            .slide("slide1")
            .expect("slide1")
            .effective_uid("c")
            .into_owned();

        // Delete slide2.
        let mut after_delete = before.clone();
        if let Some(scene) = after_delete.scenes.first_mut() {
            scene.slides.retain(|s| s.id != "slide2");
        }
        let mut deleted = after_delete.clone();
        deleted.assign_new_slide_uids(&before.slide_identities());
        assert_eq!(deleted, after_delete, "deleting assigns nothing");

        // A new slide takes the free id slide2 again.
        let mut recreated = after_delete.clone();
        if let Some(scene) = recreated.scenes.first_mut() {
            let mut fresh = before.slide("slide2").expect("slide2").clone();
            fresh.title = "New".into();
            scene.slides.push(fresh);
        }
        recreated.assign_new_slide_uids(&after_delete.slide_identities());
        let new_two = recreated.slide("slide2").expect("slide2");
        assert!(!new_two.uid.is_empty());
        assert_ne!(new_two.uid, old_two);
        assert_eq!(
            recreated
                .slide("slide1")
                .expect("slide1")
                .effective_uid("c"),
            one_uid
        );
    }

    #[test]
    fn a_duplicate_does_not_keep_its_sources_uid() {
        let mut before = course(TWO);
        if let Some(s) = before.scenes.first_mut().and_then(|s| s.slides.first_mut()) {
            s.uid = stable_uid(&[b"explicit"]);
        }
        let mut after = before.clone();
        if let Some(scene) = after.scenes.first_mut() {
            let mut copy = scene.slides.first().cloned().expect("slide");
            copy.id = "slide3".into();
            scene.slides.push(copy);
        }
        after.assign_new_slide_uids(&before.slide_identities());
        let src = after.slide("slide1").expect("slide1");
        let dup = after.slide("slide3").expect("slide3");
        assert_eq!(src.uid, stable_uid(&[b"explicit"]));
        assert!(!dup.uid.is_empty());
        assert_ne!(dup.uid, src.uid);
    }

    #[test]
    fn a_slide_under_a_new_id_keeps_its_stored_uid() {
        let mut before = course(TWO);
        if let Some(s) = before.scenes.first_mut().and_then(|s| s.slides.first_mut()) {
            s.uid = stable_uid(&[b"explicit"]);
        }
        let mut after = before.clone();
        if let Some(s) = after.scenes.first_mut().and_then(|s| s.slides.first_mut()) {
            s.id = "renamed".into();
        }
        after.assign_new_slide_uids(&before.slide_identities());
        assert_eq!(
            after.slide("renamed").expect("renamed").uid,
            stable_uid(&[b"explicit"])
        );
    }

    #[test]
    fn build_id_follows_content() {
        assert_eq!(
            Course::derive_build_id("{}", "scorm12"),
            Course::derive_build_id("{}", "scorm12")
        );
        assert_ne!(
            Course::derive_build_id("{}", "scorm12"),
            Course::derive_build_id("{ }", "scorm12")
        );
    }
}
