//! The page `--write` makes: reference, ours and the difference beside each other, worst
//! first. A plain HTML file with its pictures in a folder beside it; it loads nothing else.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use coursecraft_render::picture_compare::Difference;
use coursecraft_render::{RgbaImage, encode_png};

use super::{ProjectResult, Score, left_out, project_line, worst_first};

const HEAD: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Story import fidelity</title>
<style>
body { font: 15px/1.5 system-ui, sans-serif; margin: 2rem; color: #1c1c1c; background: #f4f4f2; }
section { margin: 0 0 2.5rem; }
h2 { font-size: 1rem; margin: 0 0 .5rem; }
.row { display: grid; grid-template-columns: repeat(3, 1fr); gap: .75rem; }
figure { margin: 0; }
img { width: 100%; height: auto; border: 1px solid #b5b5b0; background: #fff; }
</style>
</head>
<body>
<h1>Story import fidelity</h1>
<p>Each slide as published, as CourseCraft draws it, and the difference in red. Worst first; 0 is the same picture. This folder shows the projects' own slides: keep it private.</p>
"#;

pub(super) struct Report {
    dir: PathBuf,
}

impl Report {
    /// Start a report in a new or empty folder outside any repository.
    pub(super) fn create(dir: &Path) -> Result<Self, String> {
        crate::story_inspect::check_folder(dir)?;
        std::fs::create_dir_all(dir.join("pictures"))
            .map_err(|e| format!("cannot create the report folder: {e}"))?;
        Ok(Self {
            dir: dir.to_path_buf(),
        })
    }

    /// Store the pictures of one compared slide: `[reference, ours]` and their difference.
    pub(super) fn add(
        &self,
        project: usize,
        position: &str,
        [reference, ours]: [&RgbaImage; 2],
        difference: &Difference,
    ) -> Result<(), String> {
        let marked = difference_picture(reference, &difference.strength);
        for (kind, picture) in [
            ("reference", reference),
            ("ours", ours),
            ("difference", &marked),
        ] {
            let bytes = encode_png(picture).map_err(|e| e.to_string())?;
            let path = self.dir.join(picture_name(project, position, kind));
            std::fs::write(path, bytes).map_err(|e| format!("cannot write a picture: {e}"))?;
        }
        Ok(())
    }

    pub(super) fn finish(self, results: &[ProjectResult]) -> Result<(), String> {
        std::fs::write(self.dir.join("index.html"), page(results))
            .map_err(|e| format!("cannot write the report: {e}"))
    }
}

fn picture_name(project: usize, position: &str, kind: &str) -> String {
    format!("pictures/{project}-{position}-{kind}.png")
}

/// The reference in pale grey, red where the slides differ.
fn difference_picture(reference: &RgbaImage, strength: &[u8]) -> RgbaImage {
    let mut pixels = Vec::with_capacity(reference.pixels.len());
    for (pixel, strength) in reference.pixels.as_chunks::<4>().0.iter().zip(strength) {
        let grey = pixel.iter().take(3).map(|c| u32::from(*c)).sum::<u32>() / 3;
        let pale = 255 - (255 - grey) / 4;
        let red = (u32::from(*strength) * 4).min(255);
        let mix = |target: u32| ((pale * (255 - red) + target * red) / 255) as u8;
        pixels.extend([mix(214), mix(20), mix(20), 255]);
    }
    RgbaImage {
        width: reference.width,
        height: reference.height,
        pixels,
    }
}

fn page(results: &[ProjectResult]) -> String {
    let mut html = String::from(HEAD);
    html.push_str("<ul>\n");
    for project in results {
        let _ = writeln!(html, "<li>{}</li>", escape(&project_line(project)));
    }
    html.push_str("</ul>\n");
    for (project, position, score) in worst_first(results) {
        slide_section(&mut html, project, position, score);
    }
    let left: Vec<String> = results
        .iter()
        .flat_map(|p| p.slides.iter().map(move |s| (p.number, s)))
        .filter_map(|(number, s)| {
            let reason = left_out(&s.outcome)?;
            Some(format!("project {number}, slide {}: {reason}", s.position))
        })
        .collect();
    if !left.is_empty() {
        html.push_str("<h2>Not compared</h2>\n<ul>\n");
        for line in left {
            let _ = writeln!(html, "<li>{}</li>", escape(&line));
        }
        html.push_str("</ul>\n");
    }
    html.push_str("</body>\n</html>\n");
    html
}

fn slide_section(html: &mut String, project: usize, position: &str, score: Score) {
    let _ = writeln!(
        html,
        "<section>\n<h2>{:.4}: project {project}, slide {position} ({:.1}% of the slide differs clearly, mean difference {:.4})</h2>\n<div class=\"row\">",
        score.score,
        score.changed * 100.0,
        score.mean
    );
    for (kind, caption) in [
        ("reference", "Published"),
        ("ours", "CourseCraft"),
        ("difference", "Difference"),
    ] {
        let _ = writeln!(
            html,
            "<figure><img loading=\"lazy\" src=\"{}\" alt=\"{caption}, project {project}, slide {position}\"><figcaption>{caption}</figcaption></figure>",
            picture_name(project, position, kind)
        );
    }
    html.push_str("</div>\n</section>\n");
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
