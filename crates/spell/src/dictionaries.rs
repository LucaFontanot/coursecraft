//! Dictionaries beyond the bundled English (US): the bundled English (UK),
//! Hunspell files read from elsewhere, and the choice of one for a language.
//!
//! This module does no file access. The application finds and reads the files
//! and hands over their bytes, which are untrusted.

use crate::{SpellError, Speller};

#[cfg(test)]
mod tests;

/// Largest `.aff` file accepted.
pub const MAX_AFF_BYTES: usize = 4 * 1024 * 1024;
/// Largest `.dic` file accepted.
pub const MAX_DIC_BYTES: usize = 16 * 1024 * 1024;
/// Longest flag set in an `AF` line, in characters.
const MAX_ALIAS_CHARS: usize = 2048;
/// Most flags the alias numbers of both files may stand for together. The
/// parser copies a whole set for each word that names one.
const MAX_ALIASED_FLAGS: usize = 64 * 1024 * 1024;

/// Regions whose English follows the British spelling.
const BRITISH: [&str; 11] = [
    "GB", "IE", "AU", "NZ", "IN", "ZA", "SG", "HK", "MT", "NG", "KE",
];

/// Which dictionary to check a language with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The bundled English (US).
    BundledUs,
    /// The bundled English (UK).
    BundledGb,
    /// The installed dictionary at this index of the list given.
    Installed(usize),
}

/// An installed dictionary: its file name without the extension, and whether
/// the author picked the folder it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub stem: String,
    pub picked: bool,
}

/// Lower-case language and upper-case region of a BCP 47 tag.
fn split_tag(tag: &str) -> (String, Option<String>) {
    let mut parts = tag.trim().split(['-', '_']);
    let language = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts
        .find(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase);
    (language, region)
}

/// The bundled dictionary that can stand for `tag`: English only, US unless
/// the region writes British English.
#[must_use]
pub fn bundled_for(tag: &str) -> Option<Choice> {
    let (language, region) = split_tag(tag);
    if !language.is_empty() && language != "en" {
        return None;
    }
    Some(match region {
        Some(region) if BRITISH.contains(&region.as_str()) => Choice::BundledGb,
        _ => Choice::BundledUs,
    })
}

/// Whether a bundled dictionary is made for exactly this tag, so that only a
/// folder the author picked needs a look before using it.
#[must_use]
pub fn bundled_is_exact(tag: &str) -> bool {
    let (language, region) = split_tag(tag);
    (language.is_empty() || language == "en")
        && matches!(region.as_deref(), None | Some("US" | "GB"))
}

/// The dictionary to check `tag` with. A dictionary for the tag in the picked
/// folder comes first, then a bundled one made for the tag, then an installed
/// one for the tag, then the bundled English, then the closest installed one.
#[must_use]
pub fn choose(tag: &str, installed: &[Installed]) -> Option<Choice> {
    let (language, region) = split_tag(tag);
    let names: Vec<String> = installed
        .iter()
        .map(|one| one.stem.replace('-', "_").to_ascii_lowercase())
        .collect();
    let find = |picked_only: bool, wanted: &dyn Fn(&str) -> bool| {
        installed
            .iter()
            .zip(&names)
            .enumerate()
            .filter(|(_, (one, name))| (one.picked || !picked_only) && wanted(name.as_str()))
            // The picked folder wins; within it, the first name in order.
            .min_by_key(|&(_, (one, name))| (!one.picked, name.as_str()))
            .map(|(index, _)| Choice::Installed(index))
    };
    let english = language.is_empty() || language == "en";
    let exact = match &region {
        Some(region) => format!("{language}_{}", region.to_ascii_lowercase()),
        None if english => "en_us".to_owned(),
        None => language.clone(),
    };
    if let Some(choice) = find(true, &|name| name == exact) {
        return Some(choice);
    }
    let bundled = bundled_for(tag);
    if bundled_is_exact(tag) {
        return bundled;
    }
    if let Some(choice) = find(false, &|name| name == exact) {
        return Some(choice);
    }
    if bundled.is_some() {
        return bundled;
    }
    let national = format!("{language}_{language}");
    let prefix = format!("{language}_");
    find(false, &|name| name == language)
        .or_else(|| find(false, &|name| name == national))
        .or_else(|| {
            find(false, &|name| {
                name.strip_prefix(&prefix)
                    .is_some_and(|rest| rest.len() == 2)
            })
        })
        .or_else(|| find(false, &|name| name.starts_with(&prefix)))
}

/// The encoding an `.aff` file names in its `SET` line. Hunspell takes
/// ISO 8859-1 when there is none.
fn declared_encoding(aff: &[u8]) -> Result<&'static encoding_rs::Encoding, SpellError> {
    let aff = aff.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(aff);
    let name = aff
        .split(|&b| b == b'\n')
        .find_map(|line| {
            let mut words = line
                .split(u8::is_ascii_whitespace)
                .filter(|word| !word.is_empty());
            if words.next() == Some(b"SET".as_slice()) {
                words.next()
            } else {
                None
            }
        })
        .map_or_else(
            || "iso-8859-1".to_owned(),
            |name| String::from_utf8_lossy(name).to_ascii_lowercase(),
        );
    let label = match name.as_str() {
        "microsoft-cp1251" => "windows-1251".to_owned(),
        "tis620" | "tis620-2533" => "windows-874".to_owned(),
        other => other
            .strip_prefix("iso8859-")
            .map_or_else(|| other.to_owned(), |part| format!("iso-8859-{part}")),
    };
    encoding_rs::Encoding::for_label(label.as_bytes())
        .ok_or_else(|| SpellError::Dictionary(format!("unsupported encoding {name}")))
}

/// Refuse flag aliases that would make the parser use far more memory than the
/// files are long. Counted high: every `/number` as the longest alias.
fn check_aliases(aff: &str, dic: &str) -> Result<(), SpellError> {
    // The first `AF` line is the number of aliases.
    let longest = aff
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some("AF")).then(|| words.next().unwrap_or(""))
        })
        .skip(1)
        .map(|flags| flags.chars().count())
        .max()
        .unwrap_or(0);
    if longest == 0 {
        return Ok(());
    }
    let uses: usize = [aff, dic]
        .iter()
        .flat_map(|text| text.split('/').skip(1))
        .filter(|after| {
            let after = after.trim_start();
            let after = after.strip_prefix('+').unwrap_or(after);
            after.starts_with(|c: char| c.is_ascii_digit())
        })
        .count();
    if longest > MAX_ALIAS_CHARS || uses.saturating_mul(longest) > MAX_ALIASED_FLAGS {
        return Err(SpellError::Dictionary(
            "the dictionary's flag aliases are too large".to_owned(),
        ));
    }
    Ok(())
}

impl Speller {
    /// The bundled English (UK) dictionary.
    ///
    /// # Errors
    /// Returns [`SpellError`] when the dictionary does not parse.
    pub fn english_gb() -> Result<Speller, SpellError> {
        Self::from_text(
            include_str!("../dictionaries/en_GB.aff"),
            include_str!("../dictionaries/en_GB.dic"),
        )
    }

    /// A speller from the bytes of a Hunspell `.aff` and `.dic` pair, in the
    /// encoding the `.aff` names.
    ///
    /// # Errors
    /// Returns [`SpellError`] for a file over the size limits, an unknown or
    /// wrong encoding, oversize flag aliases, a dictionary that does not parse,
    /// or one dropped earlier in this run.
    pub fn from_bytes(aff: &[u8], dic: &[u8]) -> Result<Speller, SpellError> {
        fn fail(message: &str) -> Result<Speller, SpellError> {
            Err(SpellError::Dictionary(message.to_owned()))
        }
        if aff.len() > MAX_AFF_BYTES || dic.len() > MAX_DIC_BYTES {
            return fail("the dictionary is too large");
        }
        let is_utf16_or_binary = |bytes: &[u8]| {
            bytes.starts_with(&[0xff, 0xfe])
                || bytes.starts_with(&[0xfe, 0xff])
                || bytes.contains(&0)
        };
        if is_utf16_or_binary(aff) || is_utf16_or_binary(dic) {
            return fail("the dictionary is not in a supported text encoding");
        }
        let encoding = declared_encoding(aff)?;
        let decode = |bytes: &[u8]| {
            let bytes = if encoding == encoding_rs::UTF_8 {
                bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)
            } else {
                bytes
            };
            encoding
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(std::borrow::Cow::into_owned)
        };
        let (Some(aff), Some(dic)) = (decode(aff), decode(dic)) else {
            return fail("the dictionary is not in the encoding it names");
        };
        check_aliases(&aff, &dic)?;
        // A damaged file must not take the program down, whatever the parser
        // does with it.
        std::panic::catch_unwind(|| Self::from_outside_text(&aff, &dic))
            .unwrap_or_else(|_| fail("the dictionary is damaged"))
    }
}
