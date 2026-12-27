//! A player preset file of a development build before 0.22.0.

use coursecraft_course::NextRequirement;
use coursecraft_engine::Session;
use serde_json::json;

#[test]
fn a_preset_with_the_old_name_of_the_video_rule_is_imported() {
    let mut session = Session::blank("Course");
    let mut preset = session
        .execute("course.export_player", &json!({}))
        .expect("exported");
    preset["player"]["next_requires"] = json!({ "kind": "media_ends" });
    preset["player"]["show_menu"] = json!(false);
    for json in [preset.clone(), json!(preset.to_string())] {
        session
            .execute("course.import_player", &json!({ "json": json }))
            .expect("imported");
        let player = &session.course.player;
        assert_eq!(player.next_requires, NextRequirement::VideosWatched);
        assert!(!player.show_menu);
        session.undo().expect("undone");
    }

    preset["player"]["next_requires"] = json!({ "kind": "never" });
    let refused = session.execute("course.import_player", &json!({ "json": preset }));
    assert!(refused.is_err());
}
