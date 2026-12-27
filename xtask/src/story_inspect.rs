//! `cargo xtask story-inspect <project.story> -o <dir>`: unpack a project for study, every XML
//! part indented with its escaped documents opened. `cargo xtask story-inspect <before.story>
//! <after.story>`: list what changed between two saves of one project.
//!
//! The reading, what is left out and what is hidden are in `coursecraft_story::inspect`. The
//! output still holds a project's own text, so the folder has to be outside any repository.

use std::path::{Component, Path, PathBuf};

use coursecraft_story::inspect;

pub(crate) fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    const USAGE: &str = "usage: cargo xtask story-inspect <project.story> -o <dir>\n       cargo xtask story-inspect <before.story> <after.story>";
    let mut files: Vec<PathBuf> = Vec::new();
    let mut out: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => out = Some(args.next().map(PathBuf::from).ok_or(USAGE)?),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    match (files.as_slice(), out) {
        ([file], Some(dir)) => {
            check_folder(&dir)?;
            let written = inspect::files(&read(file)?);
            for (name, text) in &written {
                let path = dir.join(name);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("cannot create folder: {e}"))?;
                }
                std::fs::write(&path, text).map_err(|e| format!("cannot write a part: {e}"))?;
            }
            println!("story-inspect: {} files written", written.len());
            Ok(())
        }
        ([before, after], None) => {
            let lines = inspect::changes(&read(before)?, &read(after)?);
            for line in &lines {
                println!("{line}");
            }
            println!("story-inspect: {} changes", lines.len());
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn read(file: &Path) -> Result<std::collections::BTreeMap<String, inspect::Part>, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("cannot read the project: {e}"))?;
    inspect::parts(&bytes).map_err(|e| format!("cannot open the project: {e}"))
}

/// The output folder has to be new or empty, so two projects never mix, and outside any git
/// repository, so a sample's content is never committed.
pub(crate) fn check_folder(dir: &Path) -> Result<(), String> {
    if dir.components().any(|c| c == Component::ParentDir) {
        return Err("give the output folder without `..`".into());
    }
    if dir.exists() {
        let mut entries =
            std::fs::read_dir(dir).map_err(|e| format!("cannot read the output folder: {e}"))?;
        if entries.next().is_some() {
            return Err("the output folder is not empty".into());
        }
    }
    let full =
        std::path::absolute(dir).map_err(|e| format!("cannot find the output folder: {e}"))?;
    let real = full
        .ancestors()
        .find(|p| p.exists())
        .and_then(|p| p.canonicalize().ok())
        .ok_or("cannot find the output folder")?;
    if real.ancestors().any(|p| p.join(".git").exists()) {
        return Err(
            "the output folder is inside a git repository: choose one outside, so a sample is never committed"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_inside_the_repository_is_refused() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(check_folder(&root.join("not-there/yet")).is_err());
        assert!(check_folder(&root.join("../outside")).is_err());
        assert!(check_folder(&root.join("src")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_into_the_repository_is_refused() {
        let base = std::env::temp_dir().join(format!("story-inspect-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let link = base.join("link");
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        std::os::unix::fs::symlink(root, &link).unwrap();
        let refused = check_folder(&link.join("new"));
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir(&base);
        assert!(refused.is_err_and(|e| e.contains("git repository")));
    }

    #[test]
    fn the_arguments_say_what_to_do() {
        let run = |args: &[&str]| run(args.iter().map(|a| (*a).to_string()));
        assert!(run(&[]).is_err_and(|e| e.starts_with("usage")));
        assert!(run(&["one.story"]).is_err_and(|e| e.starts_with("usage")));
        assert!(run(&["one.story", "-o"]).is_err_and(|e| e.starts_with("usage")));
    }
}
