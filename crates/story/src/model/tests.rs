use craft_xml as xml;

use super::{AttrValue, Data, DataAction, Element, Item, Scene, Story, parse_document};

/// The same tree with every element's attributes sorted: the model keeps attribute
/// values, not their order.
fn sorted(mut el: xml::El) -> xml::El {
    el.attrs.sort();
    el.children = el
        .children
        .into_iter()
        .map(|n| match n {
            xml::Node::El(e) => xml::Node::El(sorted(e)),
            other => other,
        })
        .collect();
    el
}

fn raw(text: &str) -> xml::El {
    let options = xml::Options {
        ns_decls: true,
        ..xml::Options::local()
    };
    options.parse(text.as_bytes()).unwrap()
}

const SAMPLE: &str = r#"<story xmlns:x="urn:x" mysteryAttr="1"><sceneLst> <scene g="{guid}" name="Scene"><sldIdLst><sldId>R1</sldId></sldIdLst></scene></sceneLst><mysteryElement a="b"><data action="adjustVar"/></mysteryElement>tail text</story>"#;

#[test]
fn every_attribute_child_and_text_survives_a_round_trip() {
    let item = parse_document(SAMPLE.as_bytes()).unwrap();
    let xml::Node::El(back) = item.to_node() else {
        panic!("not an element")
    };
    assert_eq!(sorted(back), sorted(raw(SAMPLE)));
}

#[test]
fn unknown_parts_are_kept_apart_from_typed_ones() {
    let item = parse_document(SAMPLE.as_bytes()).unwrap();
    let story: &Story = item.get().unwrap();
    assert!(
        story
            .other_attrs
            .iter()
            .any(|(k, v)| k == "mysteryAttr" && v == "1")
    );
    assert!(story.other_attrs.iter().any(|(k, _)| k == "xmlns:x"));
    assert!(
        story
            .children
            .iter()
            .any(|c| matches!(c, Item::Unknown(el) if el.name == "mysteryElement"))
    );
    assert_eq!(story.text(), "tail text");
    let scene: &Scene = story
        .children
        .iter()
        .find_map(Item::get::<super::SceneLst>)
        .and_then(|l| l.first())
        .unwrap();
    assert_eq!(scene.name.as_deref(), Some("Scene"));
}

#[test]
fn values_read_typed_and_write_back_as_written() {
    let text = r#"<data action="adjustVar" action="again"/>"#;
    let item = parse_document(text.as_bytes()).unwrap();
    let data: &Data = item.get().unwrap();
    assert_eq!(data.action, Some(DataAction::AdjustVar));
    // The repeated attribute is kept, after the typed one.
    assert_eq!(
        data.other_attrs,
        vec![("action".to_string(), "again".to_string())]
    );

    let odd = DataAction::from_raw("somethingNew".to_string());
    assert_eq!(odd, DataAction::Unlisted("somethingNew".to_string()));
    assert_eq!(odd.raw(), "somethingNew");
    assert_eq!(
        data.to_el().attrs[0],
        ("action".to_string(), "adjustVar".to_string())
    );
}

#[test]
fn nil_and_empty_guids_name_nothing() {
    let text = r#"<SeekTimeline target="00000000-0000-0000-0000-000000000000"/>"#;
    let item = parse_document(text.as_bytes()).unwrap();
    let seek: &super::SeekTimeline = item.get().unwrap();
    assert_eq!(seek.target.as_ref().and_then(|g| g.get()), None);
    assert_eq!(super::Guid("{guid}".into()).get(), Some("{guid}"));
    assert_eq!(super::Guid(String::new()).get(), None);
}

#[test]
fn numbers_and_flags_read_the_format_sentinels() {
    use super::{Flag, Num};
    assert_eq!(Num("3.4028235E+38".into()).get(), None);
    assert_eq!(Num("-2147483648".into()).get(), None);
    assert_eq!(Num("NaN".into()).get(), None);
    assert_eq!(Num("12.5".into()).get(), Some(12.5));
    assert_eq!(Num("1500".into()).ms(), Some(1500));
    assert_eq!(Flag("True".into()).get(), Some(true));
    assert_eq!(Flag("0".into()).get(), Some(false));
    assert_eq!(Flag("maybe".into()).get(), None);
}
