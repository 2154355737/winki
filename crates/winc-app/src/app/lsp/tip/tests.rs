use super::*;

/// 每个字符宽 10 逻辑像素、行高 18 逻辑像素的样本：一段正文折成两行（含一个链接），之后是
/// 分隔线和两行代码。
fn sample() -> TextMap {
    let mut map = TextMap::default();
    let prose = "Returns the value of the item.";
    let link = vec![(12..17, "https://example.com/value".to_owned())];
    let para = map.push_para(Some(prose), &link);
    // 在 `of` 之前折行：第一行 `Returns the value `，第二行 `of the item.`。
    map.push_row(para, 0..18, (0.0, 18.0), &[10.0; 18]);
    map.push_row(para, 18..prose.len(), (18.0, 18.0), &[10.0; 12]);
    map.push_para(None, &[]);
    let first = map.push_para(Some("let x = 1;"), &[]);
    map.push_row(first, 0..10, (45.0, 18.0), &[10.0; 10]);
    let second = map.push_para(Some("x + 1"), &[]);
    map.push_row(second, 0..5, (63.0, 18.0), &[10.0; 5]);
    map
}

fn pos(section: usize, para: usize, byte: usize) -> TipPos {
    TipPos {
        section,
        para,
        byte,
    }
}

#[test]
fn locate_picks_the_nearest_boundary_on_wrapped_rows() {
    let map = sample();
    // 第一行第 3 个字符的右半部分取其后的边界。
    assert_eq!(map.locate(26.0, 5.0), Some((0, 3)));
    assert_eq!(map.locate(24.0, 5.0), Some((0, 2)));
    // 第二行从段落的第 18 个字节起。
    assert_eq!(map.locate(1.0, 20.0), Some((0, 18)));
    assert_eq!(map.locate(500.0, 20.0), Some((0, 30)));
    // 第二行与代码之间的分隔区：取较近的一行。
    assert_eq!(map.locate(0.0, 37.0), Some((0, 18)));
    assert_eq!(map.locate(0.0, 44.0), Some((2, 0)));
    // 全部行之上、之下取第一行、最后一行。
    assert_eq!(map.locate(30.0, -40.0), Some((0, 3)));
    assert_eq!(map.locate(30.0, 400.0), Some((3, 3)));
    assert_eq!(TextMap::default().locate(0.0, 0.0), None);
}

#[test]
fn x_of_follows_the_row_and_clamps_to_its_ends() {
    let map = sample();
    let second = &map.rows[1];
    assert_eq!(map.x_of(second, 18), 0.0);
    assert_eq!(map.x_of(second, 21), 30.0);
    assert_eq!(map.x_of(second, 0), 0.0);
    assert_eq!(map.x_of(second, 99), 120.0);
}

#[test]
fn link_at_reports_only_characters_inside_the_link() {
    let map = sample();
    assert_eq!(map.link_at(125.0, 5.0), Some("https://example.com/value"));
    assert_eq!(map.link_at(165.0, 5.0), Some("https://example.com/value"));
    assert_eq!(map.link_at(175.0, 5.0), None);
    assert_eq!(map.link_at(115.0, 5.0), None);
    // 行尾之后不属于任何字符。
    assert_eq!(map.link_at(500.0, 5.0), None);
    let links: Vec<_> = map.links_in(0, &(0..18)).collect();
    assert_eq!(links, vec![12..17]);
    assert_eq!(map.links_in(0, &(18..30)).count(), 0);
}

#[test]
fn word_selects_a_run_of_the_same_class() {
    let mut map = TextMap::default();
    let para = map.push_para(Some("foo_bar(x, 中文字) end"), &[]);
    assert_eq!(map.word(para, 2), 0..7);
    assert_eq!(map.word(para, 7), 7..8);
    let han = "foo_bar(x, ".len();
    assert_eq!(map.word(para, han + 3), han..han + 9);
    // 段落末尾取前一个字符所在的词。
    let end = "foo_bar(x, 中文字) end".len();
    assert_eq!(map.word(para, end), end - 3..end);
    let empty = map.push_para(Some(""), &[]);
    assert_eq!(map.word(empty, 0), 0..0);
}

#[test]
fn copied_text_follows_the_source_not_the_wrapped_rows() {
    let map = sample();
    let maps = [&map];
    // 跨越折行处：同一段落中的文字连续，不插入换行。
    assert_eq!(
        selected_text(&maps, pos(0, 0, 12), pos(0, 0, 24)),
        "value of the"
    );
    // 跨越分隔线和代码行：段落之间以换行连接，分隔线不计入。
    assert_eq!(
        selected_text(&maps, pos(0, 0, 18), pos(0, 3, 5)),
        "of the item.\nlet x = 1;\nx + 1"
    );
    // 止于下一段的开头时不多出换行。
    assert_eq!(selected_text(&maps, pos(0, 2, 4), pos(0, 3, 0)), "x = 1;");
    assert_eq!(
        selected_text(&maps, pos(0, 2, 0), pos(0, 2, 10)),
        "let x = 1;"
    );
}

#[test]
fn copied_text_spans_sections_in_order() {
    let mut entries = TextMap::default();
    let message = entries.push_para(Some("Unexpected token"), &[]);
    entries.push_row(message, 0..16, (0.0, 20.0), &[8.0; 16]);
    let detail = entries.push_para(Some("fake(E0001)"), &[]);
    entries.push_row(detail, 0..11, (20.0, 18.0), &[7.0; 11]);
    let tip = sample();
    let maps = [&entries, &tip];
    assert_eq!(
        selected_text(&maps, pos(0, 1, 5), pos(1, 0, 7)),
        "E0001)\nReturns"
    );
    assert_eq!(
        selected_text(&maps, pos(0, 0, 0), pos(0, 1, 11)),
        "Unexpected token\nfake(E0001)"
    );
}
