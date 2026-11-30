//! `cargo xtask story-import <folder> (--write <dir> | --compare <dir>)`: import every
//! `.story` under a local sample folder and either store a snapshot of each result, or
//! compare the results with a stored snapshot.
//!
//! This is how an importer refactor proves it does not change the output. A snapshot is
//! one JSON file per project, named by the project's position in the sorted list: the
//! course, the report and, per media file, its name, size and a content hash. The
//! snapshots hold sample content, so keep them outside the repository (a scratch folder).
//!
//! `--compare` prints project numbers and JSON paths only, never values or file names.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub(crate) fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    const USAGE: &str =
        "usage: cargo xtask story-import <folder> (--write <dir> | --compare <dir>)";
    let mut folder: Option<PathBuf> = None;
    let mut write: Option<PathBuf> = None;
    let mut compare: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--write" => write = args.next().map(PathBuf::from),
            "--compare" => compare = args.next().map(PathBuf::from),
            _ if folder.is_none() => folder = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    let folder = folder.ok_or(USAGE)?;
    let files = crate::story_files(folder)?;
    match (write, compare) {
        (Some(dir), None) => {
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create folder: {e}"))?;
            for (i, file) in files.iter().enumerate() {
                let snap = snapshot(file);
                let text = serde_json::to_string_pretty(&snap).map_err(|e| e.to_string())?;
                std::fs::write(snapshot_path(&dir, i), text)
                    .map_err(|e| format!("cannot write snapshot: {e}"))?;
            }
            println!("story-import: {} snapshots written", files.len());
            Ok(())
        }
        (None, Some(dir)) => {
            let mut changed = 0usize;
            for (i, file) in files.iter().enumerate() {
                let text = std::fs::read_to_string(snapshot_path(&dir, i))
                    .map_err(|e| format!("project {}: no snapshot: {e}", i + 1))?;
                let before: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                // Through text too, so numbers compare as the stored snapshot holds them.
                let after: Value = serde_json::to_string(&snapshot(file))
                    .and_then(|t| serde_json::from_str(&t))
                    .map_err(|e| e.to_string())?;
                let mut paths = BTreeSet::new();
                diff(&before, &after, "$", &mut paths);
                if !paths.is_empty() {
                    changed += 1;
                    println!("project {}: {} differences", i + 1, paths.len());
                    for p in paths.iter().take(40) {
                        println!("  {p}");
                    }
                }
            }
            println!(
                "story-import: {} projects, {changed} with differences",
                files.len()
            );
            if changed == 0 {
                Ok(())
            } else {
                Err("output changed".into())
            }
        }
        _ => Err(USAGE.into()),
    }
}

fn snapshot_path(dir: &Path, i: usize) -> PathBuf {
    dir.join(format!("{:03}.json", i + 1))
}

/// The import result as JSON: course, report and media fingerprints, or the error.
fn snapshot(file: &Path) -> Value {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => return json!({ "unreadable": e.kind().to_string() }),
    };
    match coursecraft_story::import_story(&bytes, "Imported") {
        Err(e) => json!({ "error": e.to_string() }),
        Ok(imported) => {
            let media: Vec<Value> = imported
                .media
                .iter()
                .map(|(name, data)| json!([name, data.len(), fnv(data)]))
                .collect();
            let notes: Vec<String> = imported
                .report
                .notes
                .iter()
                .map(ToString::to_string)
                .collect();
            json!({
                "course": serde_json::to_value(&imported.course).unwrap_or(Value::Null),
                "report": {
                    "slides": imported.report.slides,
                    "scenes": imported.report.scenes,
                    "media": imported.report.media,
                    "app_version": imported.report.app_version,
                    "notes": notes,
                },
                "media": media,
            })
        }
    }
}

/// 64-bit FNV-1a, as hex: enough to tell two media files apart.
fn fnv(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Collect the JSON paths where `a` and `b` differ.
fn diff(a: &Value, b: &Value, path: &str, out: &mut BTreeSet<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let p = format!("{path}.{k}");
                match (x.get(k), y.get(k)) {
                    (Some(l), Some(r)) => diff(l, r, &p, out),
                    (Some(_), None) => {
                        out.insert(format!("{p} (removed)"));
                    }
                    (None, Some(_)) => {
                        out.insert(format!("{p} (added)"));
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.insert(format!("{path} (length {} → {})", x.len(), y.len()));
            }
            for (i, (l, r)) in x.iter().zip(y).enumerate() {
                diff(l, r, &format!("{path}[{i}]"), out);
            }
        }
        _ if a != b => {
            out.insert(path.to_string());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_reports_paths_only() {
        let a = json!({ "x": [1, 2], "y": { "z": "secret" }, "gone": 1 });
        let b = json!({ "x": [1, 3, 4], "y": { "z": "other" }, "new": 1 });
        let mut out = BTreeSet::new();
        diff(&a, &b, "$", &mut out);
        let got: Vec<&str> = out.iter().map(String::as_str).collect();
        assert_eq!(
            got,
            [
                "$.gone (removed)",
                "$.new (added)",
                "$.x (length 2 → 3)",
                "$.x[1]",
                "$.y.z"
            ]
        );
    }
}
