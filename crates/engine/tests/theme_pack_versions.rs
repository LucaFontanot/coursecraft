//! Built-in and authored `.cctheme` pack format version rules (v1 for 0.22.1 compatibility, v2 otherwise).

use std::collections::BTreeSet;

use coursecraft_course::{PACK_FORMAT_VERSION, PackDescription};
use coursecraft_engine::{
    PackChoice, Session, build_theme_pack, builtin_theme_pack, builtin_theme_pack_list,
};
use coursecraft_format::{read_theme_pack, write_theme_pack};
use serde_json::json;

#[test]
fn all_six_builtin_theme_packs_stay_format_version_1() {
    let list = builtin_theme_pack_list();
    assert_eq!(list.len(), 6);
    for info in list {
        let pack = builtin_theme_pack(info.key).expect("built-in pack");
        assert_eq!(
            pack.description.format_version, 1,
            "{} must stay format_version 1",
            info.key
        );
        assert_eq!(
            pack.course.schema_version, 1,
            "{} course must stay schema_version 1",
            info.key
        );
        let bytes = write_theme_pack(&pack).expect("write built-in pack");
        let back = read_theme_pack(&bytes).expect("read back");
        assert_eq!(
            back.description.format_version, 1,
            "{} serialized format_version",
            info.key
        );
        assert_eq!(
            back.course.schema_version, 1,
            "{} serialized schema_version",
            info.key
        );
    }
}

#[test]
fn build_theme_pack_picks_minimum_format_version_for_course_content() {
    let mut session = Session::blank("Pack Source");
    session
        .execute("master.add", &json!({ "title": "Base" }))
        .expect("master");
    let masters: BTreeSet<String> = session
        .course
        .masters
        .iter()
        .map(|m| m.id.clone())
        .collect();
    let choice = PackChoice {
        description: PackDescription {
            format_version: PACK_FORMAT_VERSION,
            id: "pack-min-ver".to_owned(),
            name: "Min Version".to_owned(),
            ..PackDescription::default()
        },
        masters,
        templates: BTreeSet::new(),
    };

    // Plain course -> format_version 1.
    let built_v1 = build_theme_pack(&session.course, [], &choice).expect("v1 pack");
    assert_eq!(built_v1.pack.description.format_version, 1);
    assert_eq!(built_v1.pack.course.schema_version, 1);

    // Course with a v2 player theme field -> format_version 2.
    session.course.theme.player.radius = Some(10);
    let built_v2 = build_theme_pack(&session.course, [], &choice).expect("v2 pack");
    assert_eq!(built_v2.pack.description.format_version, 2);
    assert_eq!(built_v2.pack.course.schema_version, 2);
}
