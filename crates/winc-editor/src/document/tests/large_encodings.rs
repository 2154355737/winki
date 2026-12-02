//! 跨越大文件界限时的字符编码，以及追加和替换后的重新读取。

use super::*;

fn large_sample(encoding: Encoding, line: &str) -> Vec<u8> {
    let bom = encoding.encode("").unwrap();
    let bytes = encoding.encode(line).unwrap();
    let row = &bytes[bom.len()..];
    let rows = LARGE_FILE as usize / row.len() + 1;
    [bom, row.repeat(rows)].concat()
}

#[test]
fn large_encodings_open_search_edit_and_round_trip() {
    use std::sync::atomic::AtomicBool;
    use winc_search::{Matcher, Options, search_file};

    let dir = scratch("large-charsets");
    let path = dir.join("sample.txt");
    for (encoding, line, needle) in [
        (
            Encoding::Legacy(encoding_rs::BIG5),
            "這是一段繁體中文的文字，用來測試編碼的猜測是否正確。\r\n",
            "測試",
        ),
        (
            Encoding::Legacy(encoding_rs::SHIFT_JIS),
            "これは日本語の文章です。エンコーディングを推測します。\r\n",
            "日本語",
        ),
        (
            Encoding::Legacy(encoding_rs::WINDOWS_1252),
            "Ceci est un texte français avec des accents : é, è, à, ç.\r\n",
            "français",
        ),
        (Encoding::Utf16Le, "surrogate 😀 中文\r\n", "中文"),
        (Encoding::Utf16Be, "surrogate 😀 中文\r\n", "中文"),
    ] {
        let bytes = large_sample(encoding, line);
        fs::write(&path, &bytes).unwrap();
        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        assert!(doc.is_large() && !doc.readonly);
        assert_eq!(doc.encoding, encoding);
        assert_eq!(doc.text().line_content(0).slice(), line.trim_end());
        let matcher = Matcher::new(
            needle,
            Options {
                case_sensitive: true,
                whole_word: false,
                regex: false,
            },
        )
        .unwrap();
        let (found, damaged) =
            search_file(&matcher, &mut Vec::new(), &path, 1, &AtomicBool::new(false)).unwrap();
        assert!(!damaged);
        let col = line[..line.find(needle).unwrap()].chars().count();
        assert_eq!((found[0].line, found[0].cols.start), (0, col));
        doc.execute(Command::Insert("X".into()), 10, 4);
        doc.save().unwrap();
        let head = encoding.encode("X").unwrap();
        let bom_len = encoding.encode("").unwrap().len();
        let saved = fs::read(&path).unwrap();
        assert!(saved.starts_with(&head) && saved[head.len()..] == bytes[bom_len..]);
        if encoding == Encoding::Legacy(encoding_rs::BIG5) {
            doc.execute(Command::Insert("😀".into()), 10, 4);
            assert!(doc.save().unwrap_err().to_string().contains("😀"));
            assert!(fs::read(&path).unwrap() == saved);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn appended_bad_bytes_do_not_switch_a_large_utf8_log_to_a_legacy_encoding() {
    let dir = scratch("large-utf8-damage");
    let path = dir.join("log.txt");
    let mut bytes = large_sample(Encoding::Utf8, "ASCII log entry\n");
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    bytes.extend_from_slice(b"caf\xe9\n");
    fs::write(&path, &bytes).unwrap();
    doc.sync_with_disk().unwrap();
    assert!(doc.readonly && doc.encoding == Encoding::Lossy);
    assert_eq!(
        doc.text().line_content(doc.text().line_count() - 2).slice(),
        "caf�"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stateful_encoding_keeps_its_shift_state_across_output_chunks() {
    let dir = scratch("large-iso-2022-jp");
    let path = dir.join("jp.txt");
    let jp = Encoding::Legacy(encoding_rs::ISO_2022_JP);
    let japanese = "日本語".repeat(40_000);
    let mut bytes = jp.encode(&japanese).unwrap();
    bytes.push(b'\n');
    bytes.extend(b"ASCII\n".repeat(LARGE_FILE as usize / 6));
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.reopen_with_encoding(jp).unwrap();
    assert_eq!(doc.text().line_content(0).slice(), japanese.as_str());
    doc.save().unwrap();
    assert!(fs::read(&path).unwrap() == bytes);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_encoding_survives_growth_damage_and_replacement() {
    let dir = scratch("large-explicit");
    let path = dir.join("manual.txt");
    let big5 = Encoding::Legacy(encoding_rs::BIG5);
    let mut bytes = big5.encode("繁體中文\n").unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.reopen_with_encoding(big5).unwrap();
    bytes.resize(LARGE_FILE as usize, b' ');
    bytes.extend_from_slice(b"\n");
    fs::write(&path, &bytes).unwrap();
    doc.sync_with_disk().unwrap();
    assert!(doc.is_large());
    assert_eq!((doc.encoding, doc.chosen_encoding()), (big5, Some(big5)));
    bytes.push(0xff);
    fs::write(&path, bytes).unwrap();
    doc.sync_with_disk().unwrap();
    assert!(doc.readonly && doc.chosen_encoding() == Some(big5));
    fs::write(&path, "ASCII").unwrap();
    doc.sync_with_disk().unwrap();
    assert_eq!((doc.encoding, doc.chosen_encoding()), (big5, Some(big5)));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn detected_encoding_tracks_appends_and_redetects_replacements() {
    let dir = scratch("large-redetect");
    let path = dir.join("auto.txt");
    let original = "Ceci est un texte français avec des accents : é, è, à, ç.\n";
    let latin = Encoding::Legacy(encoding_rs::WINDOWS_1252);
    let mut bytes = latin.encode(original).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, latin);
    // 后续的字节强烈偏向 Shift JIS，但前面确实是原文，继续按 Windows-1252 读。
    let jp = Encoding::Legacy(encoding_rs::SHIFT_JIS);
    let row = "これは日本語の文章です。エンコーディングを推測します。\n";
    let replacement = large_sample(jp, row);
    bytes.extend_from_slice(&replacement);
    fs::write(&path, &bytes).unwrap();
    doc.sync_with_disk().unwrap();
    assert!(doc.is_large());
    assert_eq!((doc.encoding, doc.chosen_encoding()), (latin, None));
    assert_eq!(doc.text().line_content(0).slice(), original.trim_end());
    let mut changed = replacement;
    changed.resize(bytes.len() + 1, b' ');
    fs::write(&path, changed).unwrap();
    doc.sync_with_disk().unwrap();
    assert_eq!((doc.encoding, doc.chosen_encoding()), (jp, None));
    assert_eq!(doc.text().line_content(0).slice(), row.trim_end());
    fs::remove_dir_all(dir).unwrap();
}
