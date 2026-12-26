use crate::review_csv::{ReviewCommentRow, ReviewStatus, parse_review_csv, write_review_csv};

fn row(id: &str, comment: &str) -> ReviewCommentRow {
    ReviewCommentRow {
        id: id.to_owned(),
        slide_id: "s1".to_owned(),
        comment: comment.to_owned(),
        status: ReviewStatus::default(),
        ..ReviewCommentRow::default()
    }
}

fn written(comments: &[&str]) -> (String, Vec<ReviewCommentRow>) {
    let rows: Vec<ReviewCommentRow> = comments
        .iter()
        .enumerate()
        .map(|(index, comment)| row(&format!("c{index}"), comment))
        .collect();
    let bytes = write_review_csv(&rows).expect("write");
    (String::from_utf8(bytes).expect("utf-8"), rows)
}

#[test]
fn nothing_a_spreadsheet_splits_off_is_a_formula_and_texts_come_back() {
    let (csv, rows) = written(&[
        "x;=1+1;y",
        "a\t=1",
        "a\n=1",
        "a;  @x",
        "a;'=1",
        "a;''+1",
        "don't; 'quote'",
        "=lead",
    ]);
    for piece in csv.split([';', '\t', '\r', '\n']) {
        let piece = piece.trim_start_matches([' ', '"']);
        assert!(!piece.starts_with(['=', '+', '-', '@']), "{piece:?}");
    }
    assert!(csv.contains(",format_version\r\n"), "{csv}");
    let parsed = parse_review_csv(csv.as_bytes()).expect("parse");
    assert_eq!(parsed.format_version, 2);
    assert_eq!(parsed.rows, rows);
}

#[test]
fn a_file_that_needs_no_inner_guard_stays_version_1() {
    let (csv, rows) = written(&["=lead", "'=literal", "plain; text"]);
    assert!(!csv.contains("format_version"), "{csv}");
    let parsed = parse_review_csv(csv.as_bytes()).expect("parse");
    assert_eq!(parsed.format_version, 1);
    assert_eq!(parsed.rows, rows);
}

#[test]
fn full_width_signs_are_guarded_and_come_back() {
    let comments = ["\u{ff1d}1+1", "\u{ff0b}1", "'\u{ff0d}1", "a;\u{ff20}x"];
    let (csv, rows) = written(&comments);
    for guarded in ["'\u{ff1d}1+1", "'\u{ff0b}1", "''\u{ff0d}1", "a;'\u{ff20}x"] {
        assert!(csv.contains(guarded), "{csv}");
    }
    let parsed = parse_review_csv(csv.as_bytes()).expect("parse");
    assert_eq!(parsed.format_version, 2);
    assert_eq!(parsed.rows, rows);
}

/// An earlier version guarded only the front of a cell.
#[test]
fn a_version_1_file_reads_as_before() {
    let csv = "comment_id,slide_id,comment\r\nc0,s1,'=1;'=2\r\nc1,s1,\"a\n'-b\"\r\n";
    let parsed = parse_review_csv(csv.as_bytes()).expect("parse");
    let comments: Vec<&str> = parsed.rows.iter().map(|row| row.comment.as_str()).collect();
    assert_eq!(comments, ["=1;'=2", "a\n'-b"]);
}
