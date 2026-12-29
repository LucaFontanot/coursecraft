//! Courses in several languages on the command line.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use coursecraft_course::{Course, Issue};
use coursecraft_format::languages::{
    course_for_language_package, course_in_language, first_language_problem, language_problem,
};

use crate::{
    Res, StandardArg, glyph_issues, load_project_any, located_glyph_warnings,
    refuse_input_as_output, refuse_publish_outputs, run_publish, run_publish_in,
    write_course_output,
};

/// What `publish` was asked for.
pub(crate) struct Publish {
    pub course: PathBuf,
    pub player: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub out_dir: Option<PathBuf>,
    pub standard: StandardArg,
}

/// The course in one of its languages, to publish or write by itself: a further
/// language has a course id of its own.
pub(crate) fn in_language(course: &Course, tag: &str) -> Res<Course> {
    course_for_language_package(course, tag).ok_or_else(|| {
        let known: Vec<&str> = course
            .language_choices()
            .into_iter()
            .map(|(tag, _)| tag)
            .collect();
        format!(
            "the course has no language {tag:?}; it has: {}",
            known.join(", ")
        )
    })
}

/// The course as a video or a document takes it, in its main language.
pub(crate) fn for_file(course: &mut Course) {
    let main = course.main_language().to_owned();
    if let Some(shown) = coursecraft_format::languages::course_in_language_for_file(course, &main) {
        *course = shown;
    }
}

/// Refuse a course that would not play in a language that goes into the
/// package: `language`, or every further one.
pub(crate) fn check(course: &Course, language: Option<&str>) -> Res<()> {
    let problem = match language {
        Some(tag) => language_problem(course, tag),
        None => first_language_problem(course),
    };
    match problem {
        Some(problem) => Err(format!("cannot publish: {problem}")),
        None => Ok(()),
    }
}

/// `course.zip` for Italian is `course.it.zip`.
fn zip_for(zip: &Path, tag: &str) -> PathBuf {
    let stem = zip
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = match zip.extension() {
        Some(extension) => format!("{stem}.{tag}.{}", extension.to_string_lossy()),
        None => format!("{stem}.{tag}"),
    };
    zip.with_file_name(name)
}

/// Publish the course with all its languages, one of them, or one package each.
pub(crate) fn publish(args: &Publish, language: Option<&str>, each: bool) -> Res<ExitCode> {
    let run = |tag: Option<&str>, out: Option<PathBuf>, out_dir: Option<PathBuf>| {
        run_publish_in(
            tag,
            args.course.clone(),
            args.player.clone(),
            out,
            out_dir,
            args.standard,
            None,
        )
    };
    if !each {
        return run(language, args.out.clone(), args.out_dir.clone());
    }
    let course = load_project_any(&args.course)?.course;
    if !course.several_languages() {
        return run_publish(
            args.course.clone(),
            args.player.clone(),
            args.out.clone(),
            args.out_dir.clone(),
            args.standard,
            None,
        );
    }
    if args.out.is_none() && args.out_dir.is_none() {
        return Err("at least one of -o/--out or --out-dir is required".to_string());
    }
    let choices = course.language_choices();
    for (tag, _) in &choices {
        let out = args.out.as_deref().map(|zip| zip_for(zip, tag));
        let out_dir = args.out_dir.as_deref().map(|dir| dir.join(tag));
        refuse_publish_outputs(&args.course, out.as_deref(), out_dir.as_deref())?;
    }
    check(&course, None)?;
    for (tag, name) in choices {
        println!("{name} ({tag})");
        let code = run(
            Some(tag),
            args.out.as_deref().map(|zip| zip_for(zip, tag)),
            args.out_dir.as_deref().map(|dir| dir.join(tag)),
        )?;
        // One language that was not published is not a success.
        if code != ExitCode::SUCCESS {
            return Ok(code);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Write the course in one language beside its media.
pub(crate) fn one_language(course: &Path, tag: &str, out: &Path) -> Res<ExitCode> {
    refuse_input_as_output(course, out)?;
    let loaded = load_project_any(course)?;
    let shown = in_language(&loaded.course, tag)?;
    write_course_output(out, &shown, &loaded.media)?;
    println!("Wrote {}", out.display());
    Ok(ExitCode::SUCCESS)
}

/// What is wrong in the course's further languages and not in its main one:
/// the checks of a course in one language, and characters no font can draw.
pub(crate) fn issues(
    course: &Course,
    media: &[(String, Arc<[u8]>)],
    provider: Option<&dyn coursecraft_render::SystemFontProvider>,
    main: &[Issue],
) -> Vec<Issue> {
    let mut out = Vec::new();
    for language in &course.languages {
        let Some(shown) = course_in_language(course, &language.tag) else {
            continue;
        };
        let mut found = shown.validate();
        found.extend(glyph_issues(&located_glyph_warnings(
            &shown, media, provider,
        )));
        out.extend(
            found
                .into_iter()
                .filter(|issue| {
                    !main
                        .iter()
                        .any(|known| known.path == issue.path && known.message == issue.message)
                })
                .map(|mut issue| {
                    issue.message = format!("in {}: {}", language.tag, issue.message);
                    issue
                }),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn course() -> Course {
        let mut course = coursecraft_engine::Session::blank("Hello");
        course
            .execute("language.add", &json!({ "language": "it" }))
            .unwrap();
        course
            .execute(
                "language.set_text",
                &json!({ "language": "it", "id": "course/title", "text": "Ciao" }),
            )
            .unwrap();
        course.course
    }

    #[test]
    fn each_language_has_its_own_file_name() {
        assert_eq!(
            zip_for(Path::new("out/course.zip"), "pt-BR"),
            Path::new("out/course.pt-BR.zip")
        );
        assert_eq!(zip_for(Path::new("course"), "it"), Path::new("course.it"));
    }

    #[test]
    fn an_unknown_language_is_refused_with_the_ones_there_are() {
        let error = in_language(&course(), "de").unwrap_err();
        assert!(error.contains("it"), "{error}");
        assert_eq!(in_language(&course(), "it").unwrap().title, "Ciao");
    }

    #[test]
    fn a_problem_of_one_language_names_it() {
        let mut course = course();
        course.languages[0]
            .texts
            .get_mut("course/title")
            .unwrap()
            .text = "\u{e123}".to_owned();
        let main = course.validate();
        let found = issues(&course, &[], None, &main);
        assert!(
            found
                .iter()
                .any(|issue| issue.message.starts_with("in it: ")
                    && issue.message.contains("U+E123")),
            "{found:?}"
        );
        course.languages.clear();
        assert!(issues(&course, &[], None, &main).is_empty());
    }
}
