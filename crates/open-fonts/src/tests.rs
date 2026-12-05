use super::*;

fn same(name: &str) -> Option<&'static str> {
    match find(name) {
        Match::Same(f) => Some(f.name),
        _ => None,
    }
}

fn stand_in(name: &str) -> Option<&'static str> {
    match find(name) {
        Match::StandIn(f) => Some(f.name),
        _ => None,
    }
}

#[test]
fn exact_family_matches_ignoring_case_and_spaces() {
    assert_eq!(same("source sans 3"), Some("Source Sans 3"));
    assert_eq!(same("SourceSans3"), Some("Source Sans 3"));
    assert_eq!(same("  LATO "), Some("Lato"));
    assert_eq!(same("Liberation_Sans"), Some("Liberation Sans"));
    assert_eq!(same("liberation-mono"), Some("Liberation Mono"));
}

#[test]
fn weight_word_falls_back_to_base_family() {
    assert_eq!(same("Lato Light"), Some("Lato"));
    assert_eq!(same("Montserrat ExtraBold"), Some("Montserrat"));
    assert_eq!(stand_in("Arial Black"), Some("Liberation Sans"));
    assert!(matches!(find("Open Sans SemiBold"), Match::None));
}

#[test]
fn stand_in_table() {
    assert_eq!(stand_in("Calibri"), Some("Carlito"));
    assert_eq!(stand_in("Century Gothic"), Some("Montserrat"));
    assert_eq!(stand_in("Arial"), Some("Liberation Sans"));
    assert_eq!(stand_in("helvetica neue"), Some("Liberation Sans"));
    assert_eq!(stand_in("Times New Roman"), Some("Liberation Serif"));
    assert_eq!(stand_in("Courier New"), Some("Liberation Mono"));
    assert_eq!(stand_in("Georgia"), Some("Gelasio"));
    assert_eq!(stand_in("Myriad Pro"), Some("Source Sans 3"));
    assert_eq!(stand_in("Source Sans Pro"), Some("Source Sans 3"));
    assert_eq!(stand_in("Palatino Linotype"), Some("Merriweather"));
    assert_eq!(stand_in("Arial Rounded MT Bold"), Some("Nunito"));
    assert_eq!(stand_in("Gill Sans"), Some("Lato"));
    // Open Sans is not shipped; its rows stand in with Source Sans 3.
    for name in [
        "Segoe UI",
        "Tahoma",
        "Verdana",
        "Trebuchet MS",
        "Articulate",
    ] {
        assert_eq!(stand_in(name), Some("Source Sans 3"), "{name}");
    }
}

#[test]
fn stand_ins_point_at_shipped_families() {
    for (name, slug) in table::STAND_INS {
        assert!(
            families().iter().any(|f| f.slug == *slug),
            "{name} -> {slug}"
        );
    }
}

#[test]
fn every_family_has_four_distinct_faces() {
    assert_eq!(families().len(), 12);
    for family in families() {
        assert_eq!(family.faces.len(), 4, "{}", family.name);
        for style in coursecraft_course::FontStyle::ALL {
            assert_eq!(
                family.faces.iter().filter(|f| f.style == *style).count(),
                1,
                "{} {style:?}",
                family.name
            );
        }
        for face in family.faces {
            assert!(in_folder(face.file, family.slug), "{}", face.file);
        }
    }
}

#[test]
fn inter_and_open_sans_are_never_matched() {
    for name in [
        "Inter",
        "inter",
        "Open Sans",
        "OpenSans",
        "open-sans",
        "Inter Bold",
    ] {
        assert!(matches!(find(name), Match::None), "{name}");
    }
}

#[test]
fn unknown_family_has_no_match() {
    for name in [
        "",
        "   ",
        "Comic Neue Thing",
        "Wingdings",
        &"x".repeat(100_000),
    ] {
        assert!(matches!(find(name), Match::None));
    }
}

#[cfg(feature = "bundled")]
#[test]
fn every_face_is_static_truetype_with_its_licence() {
    use skrifa::MetadataProvider as _;
    const { assert!(BYTES_AVAILABLE) };
    for family in families() {
        let licence = licence_text(family).unwrap_or_default();
        assert!(
            licence.contains("SIL OPEN FONT LICENSE Version 1.1"),
            "{}",
            family.name
        );
        for face in family.faces {
            let Some(bytes) = face_bytes(family, face) else {
                panic!("no bytes for {}", face.file);
            };
            assert!(
                bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"true"),
                "{} is not TrueType",
                face.file
            );
            let Ok(font) = skrifa::FontRef::new(bytes) else {
                panic!("{} does not parse", face.file);
            };
            assert!(font.axes().is_empty(), "{} is variable", face.file);
        }
    }
}

#[cfg(not(feature = "bundled"))]
#[test]
fn without_bundled_no_bytes() {
    const { assert!(!BYTES_AVAILABLE) };
    for family in families() {
        assert!(licence_text(family).is_none());
        for face in family.faces {
            assert!(face_bytes(family, face).is_none());
        }
    }
}

#[test]
fn font_folder_match_is_exact() {
    assert!(in_folder("liberation-sans/bold.ttf", "liberation-sans"));
    assert!(!in_folder("liberation-sans/bold.ttf", "liberation"));
    assert!(!in_folder("liberation-sans/bold.ttf", "liberation-san"));
    assert!(!in_folder("lato", "lato"));
}

#[cfg(feature = "bundled")]
#[test]
fn face_of_another_family_gives_no_bytes() {
    let fams = families();
    let (Some(sans), Some(lato)) = (
        fams.iter().find(|f| f.slug == "liberation-sans"),
        fams.iter().find(|f| f.slug == "lato"),
    ) else {
        panic!("families missing");
    };
    assert!(face_bytes(lato, &sans.faces[0]).is_none());
    assert!(face_bytes(sans, &sans.faces[0]).is_some());
}
