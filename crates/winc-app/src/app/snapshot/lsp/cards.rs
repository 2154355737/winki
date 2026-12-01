//! 语言提示卡片的交互：指针移入后保持显示，内容较长时在卡片内滚动，选择并复制其中的文字，
//! 点击说明中的链接。

use winit::dpi::PhysicalPosition;
use winit::event::{MouseScrollDelta, TouchPhase};
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use super::diagnostics::count;
use super::interactive::{MAINLAND_DOC, attach, doc_texts, idle, open_signature, ready, step};
use super::*;
use crate::app::lsp::tip::{TipCard, TipHit, TipSource};
use crate::keymap::{Action, Context};

/// 说明中折行的段落数（段，30）：内容远高于卡片的最大高度。
const PARAGRAPHS: usize = 30;

/// 返回第 `i` 段说明，长度超过卡片一行，在卡片中折成两行以上。
fn paragraph(i: usize) -> String {
    format!(
        "Paragraph {i:02} describes one more rule of the rendering so that the text wraps \
         across rows; it repeats the same idea in different words to fill the card from edge \
         to edge."
    )
}

/// 返回悬停说明很长的测试服务器脚本：签名代码、分隔线、带链接的一段、[`PARAGRAPHS`] 段说明和
/// 一个两行的代码块。链接指向 `dir` 中的 `linked.rs`。
fn long_server(dir: &Path) -> String {
    let target = dir.join("linked.rs");
    std::fs::write(&target, "fn linked() {}\n").unwrap();
    let url = winc_lsp::file_uri(&target).unwrap();
    let mut value = String::from("```rust\\npub fn render(items: &[Item]) -> String\\n```\\n\\n");
    value += &format!("---\\n\\nRenders every [item]({url}) into one string.\\n\\n");
    for i in 0..PARAGRAPHS {
        value += &paragraph(i);
        value += "\\n\\n";
    }
    value += "```rust\\nlet text = render(&items);\\nassert!(!text.is_empty());\\n```";
    let short = r#"reply '{"contents":{"kind":"markdown","value":"```rust\nfn main()\n```\n\n---\n\n**Application entry point** for `main`."}}'"#;
    assert!(SERVER.contains(short));
    let long = format!(r#"reply '{{"contents":{{"kind":"markdown","value":"{value}"}}}}'"#);
    SERVER.replace(short, &long)
}

/// 启动返回长说明的服务器，等到文档登记。
fn long_app(name: &str) -> (App, PathBuf) {
    let (app, dir, key, _) = server_app(name, false);
    winc_backend::testing::write_script(&key.program, &long_server(&dir));
    (attach(app, key), dir)
}

/// 指针停在第一行的 `main` 上，等到说明卡片显示并绘制。
fn hover_main(app: &mut App) {
    app.pointer.cursor_inside = true;
    let (x, y) = app.anchor_point(3).unwrap();
    app.on_mouse_move(x + 1.0, y + app.fonts.line_height / 2.0);
    idle(app);
    wait_for(app, |app| app.lsp_hover_card().is_some());
    paint(app);
}

/// 返回本帧绘制的 `card` 的命中范围。
fn tip(app: &App, card: TipCard) -> TipHit {
    *app.hits
        .lsp_tips
        .iter()
        .find(|hit| hit.card == card)
        .unwrap()
}

/// 返回 `card` 第 `section` 部分中段落 `para` 的字节偏移 `byte` 处的窗口坐标：横坐标在该边界
/// 右侧 `dx`（逻辑像素），纵坐标在所在行的中线。
fn point(
    app: &App,
    card: TipCard,
    (section, para, byte): (usize, usize, usize),
    dx: f32,
) -> (f32, f32) {
    let hit = tip(app, card);
    let at = hit.sections[section].unwrap();
    let locate = |map: &crate::app::lsp::tip::TextMap| {
        let row = (map.rows.iter())
            .find(|row| row.para == para && row.bytes.start <= byte && byte < row.bytes.end)
            .or_else(|| map.rows.iter().rfind(|row| row.para == para))
            .unwrap();
        (map.x_of(row, byte), row.top + row.height / 2.0)
    };
    let (x, y) = match at.source {
        TipSource::Tip => locate(&app.lsp_tip_layout().borrow().map),
        TipSource::Completion => locate(&app.lsp_completion_doc().unwrap().1.borrow().map),
        TipSource::Entries(slot) => locate(&app.lsp_entry_layout(slot).borrow().map),
    };
    let scroll = app.lsp_tip_scroll(card, hit.stamp);
    (at.x + x + dx, hit.view.y - scroll + at.y + y)
}

/// 返回说明中以 `prefix` 开头的一行的序号，即该段在排版中的段落序号。
fn para_of(app: &App, prefix: &str) -> usize {
    let layout = app.lsp_tip_layout().borrow();
    layout
        .lines
        .iter()
        .position(|line| line.text.starts_with(prefix))
        .unwrap()
}

/// 在 `from` 按下左键，拖到 `to` 后松开，之后绘制一帧。
fn drag(app: &mut App, from: (f32, f32), to: (f32, f32)) {
    app.pointer.last_click = None;
    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    app.on_mouse_move(to.0, to.1);
    app.on_mouse_up(MouseButton::Left);
    paint(app);
}

/// 在 `at` 连续点击 `count` 次，之后绘制一帧。
fn click(app: &mut App, at: (f32, f32), count: usize) {
    app.pointer.last_click = None;
    app.on_mouse_move(at.0, at.1);
    for _ in 0..count {
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
    }
    paint(app);
}

/// 竖直滚动 `lines` 格滚轮（正数向上）。
fn wheel(app: &mut App, lines: f32) {
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, lines), TouchPhase::Moved);
}

/// 指针从名字经过卡片与该行之间的空隙移入卡片时，卡片保持显示；在名字上移动不重新查询；
/// 离开名字和卡片后收起，卡片中有选区时保持到在别处按下。
#[test]
fn hover_card_stays_open_while_the_pointer_moves_into_it() {
    let (mut app, dir) = long_app("lsp-card-sticky");
    hover_main(&mut app);
    let hit = tip(&app, TipCard::Hover);
    let (x, y) = app.anchor_point(3).unwrap();
    let line_h = app.fonts.line_height;
    assert!(
        hit.zone.y <= y + line_h && hit.view.y > y + line_h,
        "{hit:?}"
    );
    app.on_mouse_move(x + 2.5 * app.metrics.cell, y + line_h / 2.0);
    idle(&mut app);
    assert!(app.lsp_hover_card().is_some());
    app.on_mouse_move(x + 1.0, y + line_h + 0.5);
    idle(&mut app);
    assert!(app.lsp_hover_card().is_some());
    app.on_mouse_move(hit.view.x + 30.0, hit.view.bottom() - 10.0);
    idle(&mut app);
    assert!(app.lsp_hover_card().is_some());
    paint(&mut app);
    assert_eq!(tip(&app, TipCard::Hover).stamp, hit.stamp);
    app.on_mouse_move(hit.zone.right() + 40.0, hit.view.y + 40.0);
    idle(&mut app);
    assert!(app.lsp_hover_card().is_none());
    paint(&mut app);
    assert!(app.hits.lsp_tips.is_empty());

    // 卡片中有选区时，指针离开卡片后卡片仍保持显示，以便复制；不查询指针下的其他名字。
    hover_main(&mut app);
    let at = point(&app, TipCard::Hover, (0, 0, 2), 0.5);
    click(&mut app, at, 3);
    app.on_mouse_move(hit.zone.right() + 40.0, hit.view.y + 40.0);
    idle(&mut app);
    paint(&mut app);
    assert!(app.lsp_hover_card().is_some() && app.lsp_tip_text().is_some());
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    idle(&mut app);
    assert!(app.lsp_hover_card().is_none() && app.lsp_tip_text().is_none());
    finish_server_fixture(app, dir);
}

/// 内容高于卡片时滚轮滚动卡片而不是编辑区，滚动距离限制在内容范围内；滚动不重新排版。
#[test]
fn wheel_scrolls_a_tall_card_within_its_content_without_relayout() {
    let (mut app, dir) = long_app("lsp-card-wheel");
    hover_main(&mut app);
    let hit = tip(&app, TipCard::Hover);
    assert!(hit.view.h <= app.layout.text.h / 2.0, "{hit:?}");
    let max = hit.max_scroll();
    assert!(max > 0.0, "{hit:?}");
    app.on_mouse_move(hit.view.x + 30.0, hit.view.y + 30.0);
    idle(&mut app);
    // 在缓存中多放一项词法标记作为标记：滚动后重新排版会去掉它。
    let lines = app.lsp_tip_layout().borrow().lines.len();
    app.lsp_tip_layout().borrow_mut().tokens.push(Vec::new());
    let scroll_line = app.editor.active().unwrap().scroll_line;
    wheel(&mut app, -1.0);
    assert_eq!(app.lsp_tip_scroll(TipCard::Hover, hit.stamp), 54.0);
    let pixels = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -20.0 * f64::from(SCALE)));
    app.on_wheel_event(pixels, TouchPhase::Moved);
    assert_eq!(app.lsp_tip_scroll(TipCard::Hover, hit.stamp), 74.0);
    paint(&mut app);
    assert!(app.lsp_hover_card().is_some());
    assert_eq!(app.editor.active().unwrap().scroll_line, scroll_line);
    for _ in 0..200 {
        wheel(&mut app, -1.0);
    }
    assert_eq!(app.lsp_tip_scroll(TipCard::Hover, hit.stamp), max);
    paint(&mut app);
    // 滚到底时最后一行代码在卡片内。
    let last = app.lsp_tip_layout().borrow().lines.len() - 1;
    let (_, y) = point(&app, TipCard::Hover, (0, last, 0), 0.0);
    assert!(y < hit.view.bottom() && y > hit.view.y, "{y} {hit:?}");
    for _ in 0..200 {
        wheel(&mut app, 1.0);
    }
    assert_eq!(app.lsp_tip_scroll(TipCard::Hover, hit.stamp), 0.0);
    paint(&mut app);
    assert_eq!(app.lsp_tip_layout().borrow().tokens.len(), lines + 1);
    // 指针离开卡片后滚轮照常滚动编辑区，说明随之收起。
    app.on_mouse_move(hit.zone.right() + 40.0, hit.view.y + 40.0);
    wheel(&mut app, -1.0);
    assert!(app.lsp_hover_card().is_none());
    finish_server_fixture(app, dir);
}

/// 触控板手势开始于编辑区时，途中出现在指针下的卡片不接收该手势余下的滚动（含惯性滚动）。
/// 开始于卡片上的手势滚动卡片，见 `wheel_scrolls_a_tall_card_within_its_content_without_relayout`。
#[test]
fn a_gesture_started_elsewhere_does_not_scroll_a_card_appearing_under_it() {
    let (mut app, dir) = long_app("lsp-card-gesture");
    let pixels = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -20.0 * f64::from(SCALE)));
    let (x, y) = app.anchor_point(3).unwrap();
    app.pointer.mouse = (x, y + 10.0 * app.fonts.line_height);
    app.on_wheel_event(pixels, TouchPhase::Started);
    hover_main(&mut app);
    let hit = tip(&app, TipCard::Hover);
    app.pointer.mouse = (hit.view.x + 30.0, hit.view.y + 30.0);
    // 惯性滚动紧接着上一个事件到达，属于同一个手势。
    app.scroll.wheel.pixel_at = Some(Instant::now());
    app.on_wheel_event(pixels, TouchPhase::Moved);
    assert_eq!(app.lsp_tip_scroll(TipCard::Hover, hit.stamp), 0.0);
    finish_server_fixture(app, dir);
}

/// 拖动选择跨越代码、分隔线和折行的段落，复制得到源文字；双击选词，三击选整段。
#[test]
fn selection_follows_wrapped_rows_and_code_blocks_and_copies_the_source() {
    let (mut app, dir) = long_app("lsp-card-select");
    hover_main(&mut app);
    let caret = app.editor.active().unwrap().selection.range();
    let prose = para_of(&app, "Renders every");
    let from = point(&app, TipCard::Hover, (0, 0, 7), 0.5);
    let to = point(&app, TipCard::Hover, (0, prose, 7), 0.5);
    drag(&mut app, from, to);
    assert_eq!(
        app.lsp_tip_text().as_deref(),
        Some("render(items: &[Item]) -> String\nRenders")
    );
    assert!(app.lsp_hover_card().is_some());
    assert_eq!(app.editor.active().unwrap().selection.range(), caret);

    // 第一段折成多行：从段首拖到段尾得到连续的原文，不在折行处插入换行。
    let first = para_of(&app, "Paragraph 00");
    let text = paragraph(0);
    // 选区以选区颜色绘制在文字下方：所在一行中卡片底色的像素减少。
    let hit = tip(&app, TipCard::Hover);
    let (x, y) = point(&app, TipCard::Hover, (0, first, 10), 0.0);
    let band = Rect::new(hit.view.x + 14.0, y - 2.0, x - hit.view.x - 14.0, 4.0);
    let blank = count(&app, band, app.palette.popup_bg);
    let rows = (app.lsp_tip_layout().borrow().map.rows.iter())
        .filter(|row| row.para == first)
        .count();
    assert!(rows >= 2, "{rows}");
    let from = point(&app, TipCard::Hover, (0, first, 0), 0.5);
    let to = point(&app, TipCard::Hover, (0, first, text.len()), 0.5);
    drag(&mut app, from, to);
    assert_eq!(app.lsp_tip_text(), Some(text.clone()));
    assert!(
        count(&app, band, app.palette.popup_bg) * 4 < blank,
        "{blank}"
    );

    let word = text.find("describes").unwrap();
    let at = point(&app, TipCard::Hover, (0, first, word + 2), 0.5);
    click(&mut app, at, 2);
    assert_eq!(app.lsp_tip_text().as_deref(), Some("describes"));
    let late = text.find("edge to").unwrap();
    let at = point(&app, TipCard::Hover, (0, first, late), 0.5);
    click(&mut app, at, 3);
    assert_eq!(app.lsp_tip_text(), Some(text));

    // 在卡片外按下时选区清除。
    app.on_mouse_move(hit.zone.right() + 40.0, hit.view.y + 40.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.lsp_tip_text().is_none());
    finish_server_fixture(app, dir);
}

/// 卡片中有选区时复制快捷键复制卡片中的文字，卡片保持显示；没有选区时快捷键仍作用于编辑区；
/// 其余按键清除选区，`Esc` 收起卡片。
#[test]
fn copy_shortcut_takes_the_card_selection_only_when_there_is_one() {
    let (mut app, dir) = long_app("lsp-card-copy");
    hover_main(&mut app);
    let copy = crate::keymap::single_stroke(Action::Copy, Context::Editor);
    let c = Key::Character("c".into());
    app.select(0, 2);
    assert!(!app.lsp_card_stroke(&c, copy));
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("fn"));

    let first = para_of(&app, "Paragraph 01");
    let at = point(&app, TipCard::Hover, (0, first, 3), 0.5);
    click(&mut app, at, 3);
    assert!(app.lsp_card_stroke(&Key::Named(NamedKey::Super), None));
    assert!(app.lsp_card_stroke(&Key::Named(NamedKey::Control), None));
    assert!(app.lsp_card_stroke(&c, copy));
    assert_eq!(app.clipboard.copied, Some(paragraph(1)));
    assert!(app.lsp_hover_card().is_some() && app.lsp_tip_text().is_some());

    assert!(!app.lsp_card_stroke(&Key::Character("x".into()), None));
    assert!(app.lsp_tip_text().is_none());
    let at = point(&app, TipCard::Hover, (0, first, 3), 0.5);
    click(&mut app, at, 3);
    assert!(!app.lsp_card_stroke(&Key::Named(NamedKey::Escape), None));
    assert!(app.lsp_hover_card().is_none() && app.lsp_tip_text().is_none());
    paint(&mut app);
    assert!(app.hits.lsp_tips.is_empty());
    finish_server_fixture(app, dir);
}

/// 点击说明中的链接时打开链接，拖过链接时只选择文字；链接上显示手形指针，文字上显示文本光标。
#[test]
fn links_open_on_click_and_show_a_pointer() {
    let (mut app, dir) = long_app("lsp-card-link");
    hover_main(&mut app);
    let prose = para_of(&app, "Renders every");
    let link = "Renders every ".len();
    let on_link = point(&app, TipCard::Hover, (0, prose, link + 1), 1.0);
    let on_text = point(&app, TipCard::Hover, (0, prose, 2), 1.0);
    app.on_mouse_move(on_text.0, on_text.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    app.on_mouse_move(on_link.0, on_link.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    // 从链接拖到别处：选择文字，不打开链接。
    let from = point(&app, TipCard::Hover, (0, prose, link + 2), 0.5);
    let to = point(&app, TipCard::Hover, (0, prose, 2), 0.5);
    drag(&mut app, from, to);
    assert_eq!(app.lsp_tip_text().as_deref(), Some("nders every it"));
    let path = app.editor.active().unwrap().path.clone().unwrap();
    assert!(path.ends_with("short.rs"), "{path:?}");
    click(&mut app, on_link, 1);
    let path = app.editor.active().unwrap().path.clone().unwrap();
    assert!(path.ends_with("linked.rs"), "{path:?}");
    assert!(app.lsp_tip_text().is_none());
    finish_server_fixture(app, dir);
}

/// 签名帮助的卡片中可以选择文字，按下时不移动光标，卡片保持显示；内容放得下时滚轮不由卡片
/// 处理。
#[test]
fn signature_card_selects_text_without_moving_the_caret() {
    let (mut app, dir, _) = ready("lsp-card-signature");
    open_signature(&mut app);
    paint(&mut app);
    let caret = app.editor.active().unwrap().selection.range();
    let at = point(&app, TipCard::Signature, (0, 0, 2), 0.5);
    click(&mut app, at, 3);
    assert_eq!(
        app.lsp_tip_text().as_deref(),
        Some("main(value: i32, name: &str)")
    );
    assert_eq!(app.editor.active().unwrap().selection.range(), caret);
    assert!(app.lsp_signature_card().is_some());
    let hit = tip(&app, TipCard::Signature);
    assert_eq!(hit.max_scroll(), 0.0);
    assert!(!app.lsp_tip_wheel(MouseScrollDelta::LineDelta(0.0, -1.0)));
    finish_server_fixture(app, dir);
}

/// 指针所指的诊断卡片合并很长的说明时在卡片内滚动，「快速修复」固定在底部；指针在卡片上时
/// 仍指着该诊断。选择可以从诊断跨到说明。
#[test]
fn diagnostic_card_scrolls_its_body_and_keeps_the_footer() {
    let (mut app, dir) = long_app("lsp-card-diagnostic");
    super::diagnostics::hover_card(&mut app);
    let Hover::LspDiagnostic(index) = app.pointer.hover else {
        panic!("{:?}", app.pointer.hover);
    };
    let hit = tip(&app, TipCard::Diagnostic);
    let fix = app.hits.lsp_diagnostic_card.unwrap().fix.unwrap();
    assert!(
        hit.max_scroll() > 0.0 && hit.view.bottom() <= fix.y,
        "{hit:?} {fix:?}"
    );
    app.on_mouse_move(hit.view.x + 40.0, hit.view.y + 50.0);
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    wheel(&mut app, -2.0);
    paint(&mut app);
    assert_eq!(app.lsp_tip_scroll(TipCard::Diagnostic, hit.stamp), 108.0);
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    assert_eq!(app.hits.lsp_diagnostic_card.unwrap().fix, Some(fix));
    for _ in 0..4 {
        wheel(&mut app, 1.0);
    }
    paint(&mut app);
    let from = point(&app, TipCard::Diagnostic, (0, 0, 0), 0.5);
    let to = point(&app, TipCard::Diagnostic, (1, 0, 6), 0.5);
    drag(&mut app, from, to);
    assert_eq!(
        app.lsp_tip_text().as_deref(),
        Some("Unexpected token\nfake(E0001)\npub fn")
    );
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    // 拖到卡片下方之外：卡片保持显示并随之滚动，选区延伸到可见的末行。
    app.pointer.last_click = None;
    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(from.0, hit.zone.bottom() + 30.0);
    paint(&mut app);
    assert!(app.lsp_tip_scroll(TipCard::Diagnostic, hit.stamp) > 0.0);
    let text = app.lsp_tip_text().unwrap();
    assert!(
        text.starts_with("Unexpected token\nfake(E0001)\npub fn render"),
        "{text}"
    );
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(app.lsp_tip_text().is_some());
    // 有选区时指针离开卡片，卡片仍保持显示；在别处按下后选区清除，卡片收起。
    app.on_mouse_move(hit.zone.right() + 40.0, hit.zone.bottom() + 30.0);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    assert!(app.lsp_tip_text().is_some());
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    app.on_mouse_move(hit.zone.right() + 41.0, hit.zone.bottom() + 30.0);
    paint(&mut app);
    assert!(app.lsp_tip_text().is_none() && app.hits.lsp_tips.is_empty());
    finish_server_fixture(app, dir);
}

/// 补全说明的卡片随列表显示，可以选择并复制其中的文字，按下时列表保持打开。
#[test]
fn completion_doc_card_selects_text_and_keeps_the_list() {
    let (mut app, dir, _) = ready("lsp-card-completion");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.lsp_feature_tick(Instant::now());
    step(&mut app, NamedKey::ArrowDown);
    idle(&mut app);
    wait_for(&mut app, |app| doc_texts(app) == MAINLAND_DOC);
    paint(&mut app);
    let card = app.hits.suggest_doc.unwrap();
    assert_eq!(tip(&app, TipCard::Completion).zone, card);
    let at = point(&app, TipCard::Completion, (0, 2, 3), 0.5);
    click(&mut app, at, 3);
    assert_eq!(
        app.lsp_tip_text().as_deref(),
        Some("Finds the mainland port on route.")
    );
    assert_eq!(doc_texts(&app), MAINLAND_DOC);
    let copy = crate::keymap::single_stroke(Action::Copy, Context::Editor);
    assert!(app.lsp_card_stroke(&Key::Character("c".into()), copy));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("Finds the mainland port on route.")
    );
    finish_server_fixture(app, dir);
}

/// 截取滚动后带选区的长说明卡片，以及合并长说明、滚动后的诊断卡片；浅色与深色各一组，深色的
/// 文件名以 `-dark` 结尾。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_hover_scrolled() {
    for dark in [false, true] {
        let tag = if dark { "-dark" } else { "" };
        let (mut app, dir) = long_app("shot-lsp-hover-scrolled");
        use_theme(&mut app, dark);
        hover_main(&mut app);
        let hit = tip(&app, TipCard::Hover);
        app.on_mouse_move(hit.view.x + 40.0, hit.view.y + 40.0);
        wheel(&mut app, -2.0);
        paint(&mut app);
        let first = para_of(&app, "Paragraph 03");
        let from = point(&app, TipCard::Hover, (0, first, 15), 0.5);
        let to = point(&app, TipCard::Hover, (0, first + 1, 40), 0.5);
        drag(&mut app, from, to);
        app.on_mouse_move(to.0, to.1);
        shoot(&mut app, &format!("lsp-hover-scrolled{tag}"));
        finish_server_fixture(app, dir);

        let (mut app, dir) = long_app("shot-lsp-diagnostic-scrolled");
        use_theme(&mut app, dark);
        super::diagnostics::hover_card(&mut app);
        let hit = tip(&app, TipCard::Diagnostic);
        app.on_mouse_move(hit.view.x + 40.0, hit.view.y + 40.0);
        wheel(&mut app, -1.0);
        shoot(&mut app, &format!("lsp-diagnostic-scrolled{tag}"));
        finish_server_fixture(app, dir);
    }
}
