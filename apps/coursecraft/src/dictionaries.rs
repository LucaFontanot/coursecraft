//! Spelling dictionaries installed on the computer: the system's Hunspell
//! folders and a folder the author picks.
//!
//! The files are untrusted input. Listing and reading are bounded, and all of
//! it runs on a thread of its own.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use coursecraft_ui_egui::spell_check::{
    Choice, Installed, LoadedDictionary, MAX_AFF_BYTES, MAX_DIC_BYTES, Speller, bundled_speller,
    choose,
};

/// Most entries looked at in one folder.
const MAX_ENTRIES: usize = 4_000;

/// Where Linux and the BSDs install Hunspell dictionaries. Other systems have
/// no such folder, so there these are empty or absent.
fn system_folders() -> Vec<PathBuf> {
    [
        "/usr/share/hunspell",
        "/usr/local/share/hunspell",
        "/usr/share/myspell",
        "/usr/share/myspell/dicts",
    ]
    .iter()
    .map(PathBuf::from)
    .filter(|path| path.is_absolute())
    .collect()
}

/// Every `name.dic` with a `name.aff` beside it in `folder`.
fn list(folder: &Path, picked: bool, found: &mut Vec<(Installed, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.take(MAX_ENTRIES).flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext == "dic")
            || !path.with_extension("aff").is_file()
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        found.push((
            Installed {
                stem: stem.to_owned(),
                picked,
            },
            path,
        ));
    }
}

/// The bytes of a regular file of at most `limit` bytes.
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let fail = |error: std::io::Error| format!("{}: {error}", path.display());
    // Opening a pipe or a device could wait for ever.
    if !std::fs::metadata(path).map_err(fail)?.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let file = std::fs::File::open(path).map_err(fail)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > limit {
        return Err(format!("{} is too large", path.display()));
    }
    Ok(bytes)
}

/// Find and read the dictionary for `language` among the picked folder and
/// `system`.
pub(crate) fn load_from(
    language: &str,
    picked: Option<&Path>,
    system: &[PathBuf],
) -> LoadedDictionary {
    let mut found = Vec::new();
    if let Some(folder) = picked {
        list(folder, true, &mut found);
    }
    for folder in system {
        list(folder, false, &mut found);
    }
    let installed: Vec<Installed> = found.iter().map(|(one, _)| one.clone()).collect();
    let speller: Result<Speller, String> = match choose(language, &installed) {
        None => return LoadedDictionary::Missing,
        Some(Choice::Installed(index)) => {
            let Some((_, dic)) = found.get(index) else {
                return LoadedDictionary::Missing;
            };
            read_bounded(&dic.with_extension("aff"), MAX_AFF_BYTES).and_then(|aff| {
                let dic = read_bounded(dic, MAX_DIC_BYTES)?;
                Speller::from_bytes(&aff, &dic).map_err(|error| error.to_string())
            })
        }
        Some(bundled) => bundled_speller(bundled).map_err(|error| error.to_string()),
    };
    match speller {
        Ok(speller) => LoadedDictionary::Ready(Box::new(speller)),
        Err(error) => LoadedDictionary::Failed(error),
    }
}

/// An answer on its way: the language asked for and what was found.
pub(crate) type Pending = std::sync::mpsc::Receiver<(String, LoadedDictionary)>;

/// Load on a new thread and repaint when done.
pub(crate) fn load_in_background(language: String, folder: String, ctx: egui::Context) -> Pending {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let picked = (!folder.is_empty()).then(|| PathBuf::from(folder));
        let loaded = load_from(&language, picked.as_deref(), &system_folders());
        // The editor may have closed or asked again meanwhile.
        let _ = tx.send((language, loaded));
        ctx.request_repaint();
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "coursecraft-dictionaries-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("folder");
        path
    }

    #[test]
    fn a_dictionary_is_found_in_the_picked_folder() {
        let dir = folder("found");
        std::fs::write(dir.join("it_IT.aff"), "SET UTF-8\n").expect("aff");
        std::fs::write(dir.join("it_IT.dic"), "1\ngatto\n").expect("dic");
        let LoadedDictionary::Ready(speller) = load_from("it", Some(&dir), &[]) else {
            panic!("expected a speller");
        };
        assert!(speller.is_correct("gatto"));
        assert!(matches!(
            load_from("fr", Some(&dir), &[]),
            LoadedDictionary::Missing
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_dictionary_is_a_failure_and_a_lone_dic_is_ignored() {
        let dir = folder("damaged");
        std::fs::write(dir.join("it.aff"), "SET UTF-8\n").expect("aff");
        std::fs::write(dir.join("it.dic"), [0xff, 0xfe, 0x00]).expect("dic");
        std::fs::write(dir.join("fr.dic"), "1\nchat\n").expect("dic");
        assert!(matches!(
            load_from("it", Some(&dir), &[]),
            LoadedDictionary::Failed(_)
        ));
        assert!(matches!(
            load_from("fr", Some(&dir), &[]),
            LoadedDictionary::Missing
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
