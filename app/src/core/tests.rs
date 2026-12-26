use super::*;

/// The titles of the songs that `list` reads from `text`.
fn titles(text: &str) -> Vec<String> {
    let json = rune_json::parse(text).unwrap();
    list(json.root(), Song::read).into_iter().map(|x| x.title).collect()
}

#[test]
fn a_list_keeps_its_order_and_skips_what_is_no_song() {
    assert_eq!(titles(r#"[{"id":"a","title":"One"},{"title":"No id"},7,{"id":"b","title":"Two"}]"#), ["One", "Two"]);
}

#[test]
fn what_is_no_list_holds_nothing() {
    for text in ["[]", "{}", r#"{"0":{"id":"a","title":"One"}}"#, "null", r#""text""#, "7"] {
        assert!(titles(text).is_empty(), "{text}");
    }
}
