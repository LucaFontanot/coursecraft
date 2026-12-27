//! The stored scores a run is compared with. Projects and slides are named by a hash, so the
//! file can be kept with the code without saying which projects were used.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Outcome, ProjectResult};

/// A score has to move this far to count as better or worse. Drawing is repeatable, so only
/// a change in CourseCraft moves a score. A small icon that goes missing moves it by about
/// 0.001 and a pale card by 0.0005.
const CLEAR_CHANGE: f64 = 0.0002;
/// Largest baseline file read.
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const VERSION: u64 = 1;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Baseline {
    /// Project key, then slide key, then score.
    projects: BTreeMap<String, BTreeMap<String, f64>>,
}

/// What changed against the baseline.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Verdict {
    pub(super) worse: Vec<String>,
    pub(super) better: Vec<String>,
    /// Compared slides the baseline does not know.
    pub(super) new: usize,
    /// Slides the baseline knows whose picture is missing or refused now.
    pub(super) not_compared: usize,
    /// Projects of the baseline that the run did not see.
    pub(super) absent: usize,
}

/// The hash that stands for a project, from its folder name.
pub(super) fn project_key(folder_name: &str) -> String {
    hash(&["project", folder_name])
}

/// The hash that stands for a slide of a project, from its position.
fn slide_key(project: &str, position: &str) -> String {
    hash(&["slide", project, position])
}

fn hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    let mut out = String::new();
    for byte in hasher.finalize().iter().take(8) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Read the baseline. A missing file is an empty baseline when it `may_be_new`.
pub(super) fn load(path: &Path, may_be_new: bool) -> Result<Baseline, String> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && may_be_new => {
            return Ok(Baseline::default());
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("there is no baseline file yet: write it with --update-baseline".into());
        }
        Err(e) => return Err(format!("cannot read the baseline: {e}")),
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err("the baseline is not a file, or it is too large".into());
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("cannot read the baseline: {e}"))?;
    parse(&text).ok_or_else(|| "the file is not a story-fidelity baseline".into())
}

fn parse(text: &str) -> Option<Baseline> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("version")?.as_u64()? != VERSION {
        return None;
    }
    let mut projects = BTreeMap::new();
    for (project, slides) in value.get("projects")?.as_object()? {
        let mut scores = BTreeMap::new();
        for (slide, score) in slides.as_object()? {
            let score = score.as_f64().filter(|s| (0.0..=1.0).contains(s))?;
            scores.insert(slide.clone(), score);
        }
        projects.insert(project.clone(), scores);
    }
    Some(Baseline { projects })
}

impl Baseline {
    pub(super) fn save(&self, path: &Path) -> Result<(), String> {
        let value = json!({ "version": VERSION, "projects": self.projects });
        let mut text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        text.push('\n');
        // Written beside it first: a stopped run leaves the old file whole.
        let mut beside = path.as_os_str().to_owned();
        beside.push(".new");
        std::fs::write(&beside, text)
            .and_then(|()| std::fs::rename(&beside, path))
            .map_err(|e| format!("cannot write the baseline: {e}"))
    }

    /// Compare a run with the baseline. A slide that is no longer there or no longer drawn
    /// counts as worse; one whose picture is missing or refused is only counted.
    pub(super) fn judge(&self, results: &[ProjectResult]) -> Verdict {
        let seen: BTreeSet<&str> = results.iter().map(|p| p.key.as_str()).collect();
        let mut verdict = Verdict {
            absent: self
                .projects
                .keys()
                .filter(|key| !seen.contains(key.as_str()))
                .count(),
            ..Verdict::default()
        };
        for project in results {
            let empty = BTreeMap::new();
            let stored = self.projects.get(&project.key).unwrap_or(&empty);
            if project.error.is_some() {
                if !stored.is_empty() {
                    verdict
                        .worse
                        .push(format!("project {} is no longer compared", project.number));
                }
                continue;
            }
            let mut known = 0;
            for slide in &project.slides {
                let before = stored
                    .get(&slide_key(&project.key, &slide.position))
                    .copied();
                known += usize::from(before.is_some());
                let name = format!("project {}, slide {}", project.number, slide.position);
                verdict.add(&name, before, &slide.outcome);
            }
            if stored.len() > known {
                verdict.worse.push(format!(
                    "project {}: {} slides of the baseline are no longer in the course",
                    project.number,
                    stored.len() - known
                ));
            }
        }
        verdict
    }

    /// Take over the scores of a run. What the run could not compare keeps its old score;
    /// slides that are gone are dropped, and projects outside the run stay.
    pub(super) fn update(&mut self, results: &[ProjectResult]) {
        for project in results.iter().filter(|p| p.error.is_none()) {
            let scores = self.projects.entry(project.key.clone()).or_default();
            let mut present = BTreeSet::new();
            for slide in &project.slides {
                let key = slide_key(&project.key, &slide.position);
                if let Outcome::Compared(s) = &slide.outcome {
                    scores.insert(key.clone(), (s.score * 1_000_000.0).round() / 1_000_000.0);
                }
                present.insert(key);
            }
            scores.retain(|key, _| present.contains(key));
        }
        self.projects.retain(|_, scores| !scores.is_empty());
    }
}

impl Verdict {
    fn add(&mut self, name: &str, before: Option<f64>, outcome: &Outcome) {
        match (before, outcome) {
            (Some(before), Outcome::Compared(now)) => {
                let line = format!("{name}: {before:.5} before, {:.5} now", now.score);
                if now.score > before + CLEAR_CHANGE {
                    self.worse.push(line);
                } else if now.score < before - CLEAR_CHANGE {
                    self.better.push(line);
                }
            }
            (None, Outcome::Compared(_)) => self.new += 1,
            (Some(_), Outcome::NotDrawn(_)) => self.worse.push(format!("{name}: no longer drawn")),
            (Some(_), Outcome::NoPicture | Outcome::PictureRefused(_)) => self.not_compared += 1,
            (None, _) => {}
        }
    }
}
