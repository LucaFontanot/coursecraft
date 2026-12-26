use super::*;

fn installed(stems: &[(&str, bool)]) -> Vec<Installed> {
    stems
        .iter()
        .map(|&(stem, picked)| Installed {
            stem: stem.to_owned(),
            picked,
        })
        .collect()
}

#[test]
fn the_bundled_british_dictionary_takes_british_spelling() {
    let british = Speller::english_gb().expect("parses");
    assert!(british.is_correct("colour"));
    assert!(!british.is_correct("color"));
}

#[test]
fn english_uses_the_bundled_dictionaries() {
    let system = installed(&[("en_US", false), ("en_GB", false), ("fr_FR", false)]);
    for (tag, want) in [
        ("", Choice::BundledUs),
        ("en", Choice::BundledUs),
        ("en-US", Choice::BundledUs),
        ("en-GB", Choice::BundledGb),
        ("EN_gb", Choice::BundledGb),
        ("en-AU", Choice::BundledGb),
        ("en-CA", Choice::BundledUs),
    ] {
        assert_eq!(choose(tag, &system), Some(want), "{tag}");
    }
    let canadian = installed(&[("en_CA", false)]);
    assert_eq!(choose("en-CA", &canadian), Some(Choice::Installed(0)));
    let picked = installed(&[("en_GB", true)]);
    assert_eq!(choose("en-GB", &picked), Some(Choice::Installed(0)));
}

#[test]
fn another_language_takes_the_closest_installed_dictionary() {
    let list = installed(&[
        ("de_DE_frami", false),
        ("de_AT", false),
        ("de_DE", false),
        ("fr", false),
        ("fr_CA", false),
        ("pt_BR", false),
        ("fr", true),
    ]);
    for (tag, want) in [
        ("de", Some(2)),
        ("de-AT", Some(1)),
        ("de-LI", Some(2)),
        ("fr-CA", Some(4)),
        ("fr-FR", Some(6)),
        ("pt", Some(5)),
        ("it", None),
    ] {
        assert_eq!(choose(tag, &list), want.map(Choice::Installed), "{tag}");
    }
}

#[test]
fn an_old_encoding_named_in_set_is_read() {
    let speller = Speller::from_bytes(b"SET ISO8859-1\n", b"1\ncaf\xe9\n").expect("latin 1");
    assert!(speller.is_correct("café"));
    let cyrillic = Speller::from_bytes(b"SET KOI8-R\n", b"1\n\xcd\xc9\xd2\n").expect("koi8");
    assert!(cyrillic.is_correct("мир"));
}

#[test]
fn damaged_and_oversize_files_are_errors() {
    let huge = vec![b'a'; MAX_AFF_BYTES + 1];
    let cases: [(&[u8], &[u8]); 4] = [
        (&huge, b"1\nx\n"),
        (b"SET NONSENSE\n", b"1\nx\n"),
        (b"SET UTF-8\n", b"1\n\xff\n"),
        (b"SET UTF-8\n", b""),
    ];
    for (aff, dic) in cases {
        assert!(Speller::from_bytes(aff, dic).is_err());
    }
}

#[test]
fn flag_aliases_that_would_fill_memory_are_refused() {
    let long = "a".repeat(MAX_ALIAS_CHARS + 1);
    let aff = format!("SET UTF-8\nAF 1\nAF {long}\n");
    assert!(Speller::from_bytes(aff.as_bytes(), b"1\nx/1\n").is_err());

    let flags = "a".repeat(MAX_ALIAS_CHARS);
    let aff = format!("SET UTF-8\nAF 1\nAF {flags}\n");
    let words = MAX_ALIASED_FLAGS / MAX_ALIAS_CHARS + 1;
    let dic = format!("{words}\n{}", "x/1\n".repeat(words));
    assert!(Speller::from_bytes(aff.as_bytes(), dic.as_bytes()).is_err());

    let small = b"SET UTF-8\nAF 1\nAF ab\n";
    let speller = Speller::from_bytes(small, b"1\nchat/1\n").expect("aliases");
    assert!(speller.is_correct("chat"));
    assert!(!speller.stopped());
}
