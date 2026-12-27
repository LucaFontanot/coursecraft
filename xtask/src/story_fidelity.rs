//! `cargo xtask story-fidelity <folder> [--write <dir>] [--baseline <file>]
//! [--update-baseline]`: import every `.story` under a local folder, draw its slides and
//! compare each with a picture of the same slide in the project's published output.
//!
//! The folder holds one subfolder per project: one `.story` file and `reference/`, with
//! pictures named by slide position (`2.3.png` is the third slide of the second scene). How
//! to make them is in `docs/formats/story/importer.md`.
//!
//! The terminal names projects by their position in the sorted folder list, never by name.
//! The report of `--write` shows the slides themselves, so its folder has to be outside any
//! repository. The baseline holds only hashes and scores.

mod baseline;
mod report;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coursecraft_course::{Animation, Course, ObjectKind, Size, Slide};
use coursecraft_render::picture_compare::{compare, resize_rgba};
use coursecraft_render::{
    MAX_RENDER_WIDTH, MIN_RENDER_WIDTH, MediaFetch, MediaSource, RenderError, RenderMode,
    RenderOptions, RgbaImage, decode_png, render_slide_rgba,
};

use baseline::Baseline;
use report::Report;

const USAGE: &str = "usage: cargo xtask story-fidelity <folder> [--write <report folder>] [--baseline <file>] [--update-baseline]";
/// Largest reference picture file read.
const MAX_PICTURE_BYTES: u64 = 64 * 1024 * 1024;
/// Most project folders read in one run.
const MAX_PROJECTS: usize = 1_000;
/// How many of the worst slides the terminal lists.
const WORST_LISTED: usize = 10;
/// How many left-out slides the terminal explains per project.
const REASONS_LISTED: usize = 20;

#[derive(Debug, Default, PartialEq)]
struct Options {
    folder: PathBuf,
    write: Option<PathBuf>,
    baseline: Option<PathBuf>,
    update: bool,
}

/// How one slide compares with its picture; `0` is the same.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Score {
    score: f64,
    mean: f64,
    changed: f64,
}

#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    Compared(Score),
    /// `reference/` has no picture for the slide.
    NoPicture,
    /// The picture is broken, too large, or not of the whole slide.
    PictureRefused(String),
    /// CourseCraft could not draw the slide.
    NotDrawn(String),
}

struct SlideResult {
    /// `<scene>.<slide>`, counted from 1.
    position: String,
    outcome: Outcome,
}

struct ProjectResult {
    /// Position in the sorted folder list, from 1.
    number: usize,
    /// The hash that stands for the project in the baseline.
    key: String,
    slides: Vec<SlideResult>,
    /// Pictures in `reference/` that belong to no slide.
    unused_pictures: usize,
    /// Why nothing was compared: no `.story`, or it does not import.
    error: Option<String>,
}

pub(crate) fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    execute(&options(args)?)
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut out = Options::default();
    let mut folder: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--write" => out.write = Some(args.next().map(PathBuf::from).ok_or(USAGE)?),
            "--baseline" => out.baseline = Some(args.next().map(PathBuf::from).ok_or(USAGE)?),
            "--update-baseline" => out.update = true,
            _ if folder.is_none() && !arg.starts_with("--") => folder = Some(arg.into()),
            _ => return Err(USAGE.into()),
        }
    }
    if out.update && out.baseline.is_none() {
        return Err("--update-baseline needs --baseline <file>".into());
    }
    out.folder = folder.ok_or(USAGE)?;
    Ok(out)
}

fn execute(options: &Options) -> Result<(), String> {
    let projects = project_folders(&options.folder)?;
    let stored = match &options.baseline {
        Some(path) => Some(baseline::load(path, options.update)?),
        None => None,
    };
    let report = options.write.as_deref().map(Report::create).transpose()?;

    let mut results = Vec::new();
    for (i, dir) in projects.iter().enumerate() {
        let result = measure_project(i + 1, dir, report.as_ref())?;
        print_project(&result);
        results.push(result);
    }
    print_worst(&results);
    if let Some(report) = report {
        report.finish(&results)?;
        println!("story-fidelity: report written, open its index.html");
    }
    match (stored, &options.baseline) {
        (Some(stored), Some(path)) => against_baseline(stored, path, &results, options.update),
        _ => Ok(()),
    }
}

/// Print what got better or worse than `stored`. Fails when a slide got clearly worse, unless
/// the baseline is being updated.
fn against_baseline(
    mut stored: Baseline,
    path: &Path,
    results: &[ProjectResult],
    update: bool,
) -> Result<(), String> {
    let verdict = stored.judge(results);
    for line in &verdict.better {
        println!("better: {line}");
    }
    for line in &verdict.worse {
        println!("worse: {line}");
    }
    println!(
        "story-fidelity: {} worse, {} better, {} not in the baseline, {} in the baseline without a usable picture now, {} projects of the baseline not in this folder",
        verdict.worse.len(),
        verdict.better.len(),
        verdict.new,
        verdict.not_compared,
        verdict.absent
    );
    if update {
        stored.update(results);
        stored.save(path)?;
        println!("story-fidelity: baseline written");
        return Ok(());
    }
    if verdict.worse.is_empty() {
        Ok(())
    } else {
        Err("slides got clearly worse than the baseline".into())
    }
}

/// The project folders, sorted. Links are left out, so a run stays inside `folder`.
fn project_folders(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(folder).map_err(|e| format!("cannot read folder: {e}"))?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    if dirs.is_empty() {
        return Err("no project folders in the folder".into());
    }
    if dirs.len() > MAX_PROJECTS {
        return Err(format!("more than {MAX_PROJECTS} project folders"));
    }
    Ok(dirs)
}

fn measure_project(
    number: usize,
    dir: &Path,
    report: Option<&Report>,
) -> Result<ProjectResult, String> {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let mut result = ProjectResult {
        number,
        key: baseline::project_key(&name),
        slides: Vec::new(),
        unused_pictures: 0,
        error: None,
    };
    match import_project(dir) {
        Ok((course, media)) => {
            let reference = dir.join("reference");
            if reference.is_symlink() {
                result.error = Some("its reference folder is a link".into());
                return Ok(result);
            }
            result.slides = measure_slides(number, &course, &media, &reference, report)?;
            result.unused_pictures = unused_pictures(&reference, &result.slides);
        }
        Err(e) => result.error = Some(e),
    }
    Ok(result)
}

/// The course's media, by name.
struct Media(HashMap<String, Arc<[u8]>>);

impl MediaSource for Media {
    fn get(&self, src: &str) -> MediaFetch {
        self.0
            .get(src)
            .cloned()
            .map_or(MediaFetch::Missing, MediaFetch::Ready)
    }
}

/// Import the folder's one `.story`. Fonts the course does not carry get the open-licence
/// stand-ins, whatever this computer has installed, so scores are the same on every computer.
fn import_project(dir: &Path) -> Result<(Course, Media), String> {
    let file = story_file(dir)?;
    let size = std::fs::metadata(&file)
        .map_err(|e| format!("cannot read the project: {e}"))?
        .len();
    if size > coursecraft_story::MAX_TOTAL_BYTES {
        return Err("the project file is too large".into());
    }
    let bytes = std::fs::read(&file).map_err(|e| format!("cannot read the project: {e}"))?;
    let mut imported = coursecraft_story::import_story(&bytes, "Imported")
        .map_err(|e| format!("cannot import the project: {e}"))?;
    coursecraft_open_fonts::attach(&mut imported.course, &mut imported.media, &|_| false);
    let media = imported
        .media
        .into_iter()
        .map(|(name, data)| (name, Arc::from(data)))
        .collect();
    Ok((imported.course, Media(media)))
}

fn story_file(dir: &Path) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read folder: {e}"))?;
    let mut files = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("story"))
        });
    match (files.next(), files.next()) {
        (Some(file), None) => Ok(file),
        (None, _) => Err("no .story file in the project folder".into()),
        (Some(_), Some(_)) => Err("more than one .story file in the project folder".into()),
    }
}

fn measure_slides(
    number: usize,
    course: &Course,
    media: &Media,
    reference: &Path,
    report: Option<&Report>,
) -> Result<Vec<SlideResult>, String> {
    let mut results = Vec::new();
    for (scene_index, scene) in course.scenes.iter().enumerate() {
        for (slide_index, slide) in scene.slides.iter().enumerate() {
            let position = format!("{}.{}", scene_index + 1, slide_index + 1);
            let picture = reference.join(format!("{position}.png"));
            let outcome = match load_reference(&picture, course.slide_size) {
                Ok(None) => Outcome::NoPicture,
                Err(reason) => Outcome::PictureRefused(reason),
                Ok(Some(wanted)) => match draw(course, slide, wanted.width, media) {
                    Err(reason) => Outcome::NotDrawn(reason),
                    Ok(drawn) => measure(&wanted, &drawn, number, &position, report)?,
                },
            };
            results.push(SlideResult { position, outcome });
        }
    }
    Ok(results)
}

/// Compare a drawn slide with its picture, and keep both for the report.
fn measure(
    wanted: &RgbaImage,
    drawn: &RgbaImage,
    number: usize,
    position: &str,
    report: Option<&Report>,
) -> Result<Outcome, String> {
    let no_pixels = || Ok(Outcome::NotDrawn("the drawn slide has no pixels".into()));
    let Some(drawn) = resize_rgba(drawn, wanted.width, wanted.height) else {
        return no_pixels();
    };
    let Some(difference) = compare(wanted, &drawn) else {
        return no_pixels();
    };
    let score = Score {
        score: difference.score(),
        mean: difference.mean,
        changed: difference.changed,
    };
    if let Some(report) = report {
        report.add(number, position, [wanted, &drawn], &difference)?;
    }
    Ok(Outcome::Compared(score))
}

/// The slide as it stands when everything has come in and nothing was clicked.
fn draw(
    course: &Course,
    slide: &Slide,
    width: u32,
    media: &dyn MediaSource,
) -> Result<RgbaImage, String> {
    let options = RenderOptions {
        width,
        mode: RenderMode::Player,
        layers: Vec::new(),
        at_ms: Some(settled_ms(course, slide)),
    };
    render_slide_rgba(course, &slide.id, &options, media).map_err(|e| match e {
        // The problems quote the course's own names.
        RenderError::NotPlayable(problems) => {
            format!("the course cannot play ({} problems)", problems.len())
        }
        other => other.to_string(),
    })
}

/// When the last object of the slide and its masters has come in, entrance included. Always
/// before the end of the timeline, where exits are over and end-of-timeline triggers run.
fn settled_ms(course: &Course, slide: &Slide) -> u32 {
    let mut settled = 0;
    for surface in std::iter::once(slide).chain(course.slide_masters(slide)) {
        for object in &surface.objects {
            if !matches!(object.kind, ObjectKind::Audio { .. }) {
                settled = settled.max(arrival_ms(object.timing.start_ms, object.entrance.as_ref()));
            }
        }
        for group in &surface.groups {
            if let Some(timing) = surface.group_timing(&group.id, None) {
                settled = settled.max(arrival_ms(timing.start_ms, group.entrance.as_ref()));
            }
        }
    }
    settled.min(slide.duration_ms.saturating_sub(1))
}

/// When something that starts at `start_ms` has finished its entrance.
fn arrival_ms(start_ms: u32, entrance: Option<&Animation>) -> u32 {
    let Some(entrance) = entrance else {
        return start_ms;
    };
    let last_paragraph = entrance
        .custom_paragraph_starts()
        .and_then(|starts| starts.iter().max().copied())
        .unwrap_or(0);
    start_ms
        .saturating_add(last_paragraph)
        .saturating_add(entrance.duration_ms)
}

/// Read a reference picture: `None` when there is none, an error when it cannot be used.
fn load_reference(path: &Path, slide: Size) -> Result<Option<RgbaImage>, String> {
    // Not through a link, so a run stays inside the folder.
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read it: {e}")),
    };
    if !meta.is_file() {
        return Err("it is not a file".into());
    }
    if meta.len() > MAX_PICTURE_BYTES {
        return Err("the file is too large".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read it: {e}"))?;
    let (width, height) = png_size(&bytes).ok_or("it is not a PNG picture")?;
    check_size(width, height, slide)?;
    decode_png(&bytes).map(Some).map_err(|e| e.to_string())
}

/// The size a PNG states in its header, read before anything is decoded.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let size = header.get(4..)?.strip_prefix(b"IHDR")?;
    let number = |at: usize| Some(u32::from_be_bytes(size.get(at..at + 4)?.try_into().ok()?));
    Some((number(0)?, number(4)?))
}

/// Refuse a picture CourseCraft cannot draw at, or that is not of the slide alone.
fn check_size(width: u32, height: u32, slide: Size) -> Result<(), String> {
    let allowed = MIN_RENDER_WIDTH..=MAX_RENDER_WIDTH;
    if !allowed.contains(&width) || !allowed.contains(&height) {
        return Err(format!(
            "it is {width} x {height} pixels; each side has to be {MIN_RENDER_WIDTH} to {MAX_RENDER_WIDTH}"
        ));
    }
    let expected = f64::from(width) * f64::from(slide.h) / f64::from(slide.w.max(1));
    if (f64::from(height) - expected).abs() > (expected * 0.02).max(1.0) {
        return Err(format!(
            "it is {width} x {height} pixels, not the shape of the slide ({} x {}): crop it to the slide, without the player around it",
            slide.w, slide.h
        ));
    }
    Ok(())
}

/// How many pictures in `reference/` belong to no slide: a sign of wrong numbering.
fn unused_pictures(reference: &Path, slides: &[SlideResult]) -> usize {
    let used: BTreeSet<String> = slides
        .iter()
        .map(|s| format!("{}.png", s.position))
        .collect();
    let Ok(entries) = std::fs::read_dir(reference) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.to_ascii_lowercase().ends_with(".png") && !used.contains(name))
        .count()
}

/// The compared slides of all projects as (project number, position, score), worst first.
fn worst_first(results: &[ProjectResult]) -> Vec<(usize, &str, Score)> {
    let mut all: Vec<(usize, &str, Score)> = results
        .iter()
        .flat_map(|p| p.slides.iter().map(move |s| (p.number, s)))
        .filter_map(|(number, s)| match &s.outcome {
            Outcome::Compared(score) => Some((number, s.position.as_str(), *score)),
            _ => None,
        })
        .collect();
    all.sort_by(|a, b| b.2.score.total_cmp(&a.2.score));
    all
}

/// Why a slide with something wrong was not compared. A missing picture is only counted.
fn left_out(outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::PictureRefused(reason) => Some(format!("picture refused: {reason}")),
        Outcome::NotDrawn(reason) => Some(format!("not drawn: {reason}")),
        Outcome::Compared(_) | Outcome::NoPicture => None,
    }
}

/// One line on a project: its counts and scores, or why nothing was compared.
fn project_line(result: &ProjectResult) -> String {
    if let Some(error) = &result.error {
        return format!("project {}: {error}", result.number);
    }
    let count =
        |wanted: fn(&Outcome) -> bool| result.slides.iter().filter(|s| wanted(&s.outcome)).count();
    let ranked = worst_first(std::slice::from_ref(result));
    let mut line = format!(
        "project {}: {} slides, {} compared",
        result.number,
        result.slides.len(),
        ranked.len()
    );
    if let Some((_, position, worst)) = ranked.first() {
        let mean = ranked.iter().map(|(.., s)| s.score).sum::<f64>() / ranked.len() as f64;
        line.push_str(&format!(
            ", mean {mean:.4}, worst {:.4} (slide {position})",
            worst.score
        ));
    }
    for (n, what) in [
        (count(|o| *o == Outcome::NoPicture), "without a picture"),
        (
            count(|o| matches!(o, Outcome::PictureRefused(_))),
            "with a refused picture",
        ),
        (count(|o| matches!(o, Outcome::NotDrawn(_))), "not drawn"),
        (result.unused_pictures, "pictures that belong to no slide"),
    ] {
        if n > 0 {
            line.push_str(&format!(", {n} {what}"));
        }
    }
    line
}

fn print_project(result: &ProjectResult) {
    println!("{}", project_line(result));
    let reasons: Vec<String> = result
        .slides
        .iter()
        .filter_map(|s| Some(format!("  slide {}: {}", s.position, left_out(&s.outcome)?)))
        .collect();
    for reason in reasons.iter().take(REASONS_LISTED) {
        println!("{reason}");
    }
    if reasons.len() > REASONS_LISTED {
        println!("  and {} more", reasons.len() - REASONS_LISTED);
    }
}

fn print_worst(results: &[ProjectResult]) {
    let ranked = worst_first(results);
    println!(
        "story-fidelity: {} projects, {} slides compared",
        results.len(),
        ranked.len()
    );
    if ranked.is_empty() {
        return;
    }
    println!("worst slides (0 is the same picture):");
    for (number, position, s) in ranked.iter().take(WORST_LISTED) {
        println!(
            "  {:.4}  project {number}, slide {position}: {:.1}% of the slide differs clearly, mean difference {:.4}",
            s.score,
            s.changed * 100.0,
            s.mean
        );
    }
}
