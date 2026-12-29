//! Hunspell dictionary encoding, BOM and UTF-16 rejection tests.

use coursecraft_spell::Speller;

#[test]
fn hunspell_encodings_and_utf8_bom_load_cleanly() {
    let aff_utf8_crlf = b"\xEF\xBB\xBFSET UTF-8\r\nTRY esianrtolcdugmphbyfvkwz\r\n";
    let dic_utf8_crlf = "2\r\ncaf\u{00E9}\r\nna\u{00EF}ve\r\n".as_bytes();
    let speller = Speller::from_bytes(aff_utf8_crlf, dic_utf8_crlf).expect("UTF-8 BOM CRLF");
    assert!(speller.is_correct("caf\u{00E9}"));
    assert!(speller.is_correct("na\u{00EF}ve"));
    assert!(!speller.is_correct("zxqjv"));

    let speller = Speller::from_bytes(b"SET UTF8\nTRY abcdef\n", "1\ncaf\u{00E9}\n".as_bytes())
        .expect("SET UTF8");
    assert!(speller.is_correct("caf\u{00E9}"));

    let speller =
        Speller::from_bytes(b"TRY abcdef\n", b"2\ncaf\xE9\n\xFCber\n").expect("default latin1");
    assert!(speller.is_correct("caf\u{00E9}"));
    assert!(speller.is_correct("\u{00FC}ber"));

    let speller = Speller::from_bytes(b"SET ISO8859-15\n", b"1\nc\xBDur\n").expect("ISO8859-15");
    assert!(speller.is_correct("c\u{0153}ur"));

    let speller =
        Speller::from_bytes(b"SET KOI8-R\n", b"1\n\xD0\xD2\xC9\xD7\xC5\xD4\n").expect("KOI8-R");
    assert!(speller.is_correct("\u{043F}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}"));

    let speller = Speller::from_bytes(b"SET MICROSOFT-CP1251\n", b"1\n\xEF\xF0\xE8\xE2\xE5\xF2\n")
        .expect("CP1251");
    assert!(speller.is_correct("\u{043F}\u{0440}\u{0438}\u{0432}\u{0435}\u{0442}"));

    let speller = Speller::from_bytes(b"SET TIS620-2533\n", b"1\n\xA1\xA2\n").expect("TIS-620");
    assert!(speller.is_correct("\u{0E01}\u{0E02}"));

    let speller =
        Speller::from_bytes(b"SET ISO8859-2\n", b"1\n\xBF\xF3\xB3\xE6\n").expect("ISO8859-2");
    assert!(speller.is_correct("\u{017C}\u{00F3}\u{0142}\u{0107}"));

    let speller = Speller::from_bytes(
        b"# SET BOGUS_ENC\nSET UTF-8\n",
        "1\ncaf\u{00E9}\n".as_bytes(),
    )
    .expect("commented SET ignored");
    assert!(speller.is_correct("caf\u{00E9}"));

    assert!(Speller::from_bytes(b"SET UTF-8\n", b"1\n\xFF\xFE\n").is_err());
}

#[test]
fn utf16_boms_and_nul_bytes_are_rejected_cleanly() {
    let aff_utf16le = b"\xFF\xFES\x00E\x00T\x00 \x00U\x00T\x00F\x00-\x008\x00\n\x00";
    assert!(Speller::from_bytes(aff_utf16le, b"1\nhello\n").is_err());

    let aff_utf16be = b"\xFE\xFF\x00S\x00E\x00T\x00 \x00U\x00T\x00F\x00-\x008\x00\n";
    assert!(Speller::from_bytes(aff_utf16be, b"1\nhello\n").is_err());

    let dic_utf16le = b"\xFF\xFE1\x00\n\x00h\x00i\x00\n\x00";
    assert!(Speller::from_bytes(b"SET UTF-8\n", dic_utf16le).is_err());

    assert!(Speller::from_bytes(b"SET ISO8859-1\n\x00", b"1\nhello\n").is_err());
}
