//! 诊断的显示：概览标尺上的标记、未使用与弃用的文字样式，以及合并悬停说明和快速修复的
//! 诊断卡片。

use winc_lsp::{Diagnostic, DiagnosticTags, Position, PositionEncoding, Range, Severity, SyncKind};

use super::interactive::{idle, ready};
use super::*;
use crate::app::input::context_menu::MenuTarget;
use crate::layout::{MARK_LANE, Ruler};

/// 返回第 `line` 行 `start..end` 列（UTF-16）的诊断。
fn item(
    line: usize,
    (start, end): (usize, usize),
    severity: Severity,
    tags: DiagnosticTags,
) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: Position {
                line,
                character: start,
            },
            end: Position {
                line,
                character: end,
            },
        },
        severity: Some(severity),
        message: format!("{severity:?}"),
        source: Some("sample".into()),
        code: None,
        tags,
    }
}

/// 未使用的标记。
const UNNECESSARY: DiagnosticTags = DiagnosticTags {
    unnecessary: true,
    deprecated: false,
};

/// 弃用的标记。
const DEPRECATED: DiagnosticTags = DiagnosticTags {
    unnecessary: false,
    deprecated: true,
};

/// 带未使用的导入、弃用的调用和未使用的变量的示例代码，其后补足 `rows` 行；`dark` 为是否使用
/// 深色配色。
fn tagged_app(name: &str, rows: usize, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let file = dir.join("tagged.rs");
    let mut code = String::from(
        "use std::fmt;\nfn main() {\n    let old = legacy();\n    let unused = 1;\n}\n",
    );
    code.push_str(&"// filler\n".repeat(rows));
    std::fs::write(&file, code).unwrap();
    let mut app = app_with(&file, dark);
    app.config.lsp_enabled = Some(true);
    let doc = app.editor.active_mut().unwrap();
    doc.attach_lsp(PositionEncoding::Utf16, SyncKind::None)
        .unwrap();
    let items = vec![
        item(0, (4, 12), Severity::Hint, UNNECESSARY),
        item(2, (14, 20), Severity::Hint, DEPRECATED),
        item(3, (8, 14), Severity::Warning, UNNECESSARY),
    ];
    assert!(doc.set_lsp_diagnostics(doc.revision, items));
    paint(&mut app);
    (app, dir)
}

/// 返回当前文档 `line` 行 `start..end` 列文字所占的屏幕区域（逻辑像素）。
fn text_span(app: &App, line: usize, (start, end): (usize, usize)) -> Rect {
    let doc = app.editor.active().unwrap();
    let base = doc.text().line_start(line);
    let (x0, y) = app.anchor_point(base + start).unwrap();
    let (x1, _) = app.anchor_point(base + end).unwrap();
    Rect::new(x0, y, x1 - x0, app.fonts.line_height)
}

/// 统计 `rect` 中颜色接近 `color` 的像素数。
pub(super) fn count(app: &App, rect: Rect, color: Color) -> usize {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let rows = (rect.y * SCALE) as usize..(rect.bottom() * SCALE) as usize;
    let columns = (rect.x * SCALE) as usize..(rect.right() * SCALE) as usize;
    let row = |y: usize| &image.pixels[y * image.width as usize..][columns.clone()];
    rows.flat_map(row).filter(|&&px| near(px, color)).count()
}

/// 返回 `rect` 下沿 4 逻辑像素高的一条，波浪下划线绘制在其中。
fn underline_band(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.bottom() - 4.0, rect.w, 4.0)
}

/// 未使用的提示改用淡色文字、不画波浪线；弃用的提示画删除线、不画波浪线；级别为警告的未使用
/// 诊断仍画波浪线，文字不变淡。
#[test]
fn tagged_diagnostics_fade_or_strike_instead_of_curling() {
    let (app, dir) = tagged_app("lsp-tags", 0, false);
    let p = &*app.palette;

    let faded = text_span(&app, 0, (4, 12));
    assert!(count(&app, faded, p.text_dim) > 0);
    assert_eq!(count(&app, faded, p.text), 0);
    assert_eq!(count(&app, underline_band(faded), p.text_muted), 0);

    let deprecated = text_span(&app, 2, (14, 20));
    let (top, middle) = strike_rows(&app, deprecated, p.token(winc_syntax::TokenKind::Function));
    // 删除线宽 1 逻辑像素，与波浪下划线的笔宽相同；中线与小写字母高度的一半相差不超过半个物理像素。
    assert_eq!(top.len(), SCALE as usize, "{top:?}");
    let x_middle = middle - app.metrics.mono.x_height / 2.0;
    let center = top[0] + 0.5;
    assert!(
        (center - x_middle).abs() <= 0.5 / SCALE,
        "{center} {x_middle}"
    );
    assert_eq!(count(&app, underline_band(deprecated), p.text_muted), 0);

    let unused = text_span(&app, 3, (8, 14));
    assert!(count(&app, underline_band(unused), p.warning) > 0);
    assert_eq!(count(&app, unused, p.text_dim), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 返回 `span` 中整行都是颜色 `ink` 的物理像素行（逻辑像素坐标）和该行文字的基线。
///
/// 删除线左右与字符的步进对齐：左侧的空格处没有删除线，右侧的下一个字符处删除线不连续。基线的
/// 算法与编辑区绘制文字时相同。
fn strike_rows(app: &App, span: Rect, ink: Color) -> (Vec<f32>, f32) {
    let px = 1.0 / SCALE;
    let full = |w: f32| (w * SCALE) as usize;
    let rows = (0..(span.h * SCALE) as usize)
        .map(|dy| span.y + dy as f32 * px)
        .filter(|&y| count(app, Rect::new(span.x, y, span.w, px), ink) == full(span.w))
        .collect::<Vec<_>>();
    let cell = app.metrics.cell;
    for &y in &rows {
        assert_eq!(count(app, Rect::new(span.x - cell, y, cell, px), ink), 0);
        let next = Rect::new(span.right(), y, cell, px);
        assert!(count(app, next, ink) < full(cell), "{y}");
    }
    let m = app.metrics.mono;
    let lead = (app.fonts.line_height - (m.ascent + m.descent)) / 2.0 + m.ascent;
    (rows, (span.y + lead).round())
}

/// 概览标尺在诊断所在行的位置画出错误和警告的标记，提示不画。
#[test]
fn ruler_marks_errors_and_warnings_at_their_rows() {
    let (mut app, dir) = tagged_app("lsp-ruler", 300, false);
    let doc = app.editor.active_mut().unwrap();
    let items = vec![
        item(200, (0, 2), Severity::Error, DiagnosticTags::default()),
        item(250, (0, 2), Severity::Warning, DiagnosticTags::default()),
        item(280, (0, 2), Severity::Hint, DiagnosticTags::default()),
    ];
    assert!(doc.set_lsp_diagnostics(doc.revision, items));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let ruler = Ruler::new(app.layout.editor, doc.row_count());
    let mark = |line: usize| {
        let rect = ruler.rect(MARK_LANE, doc.row_of(line)..doc.row_of(line) + 1);
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let p = &*app.palette;
    assert!(near(pixel(&app, mark(200)), p.error));
    assert!(near(pixel(&app, mark(250)), p.warning));
    let hint = pixel(&app, mark(280));
    assert!(
        !near(hint, p.text_muted) && !near(hint, p.warning),
        "{hint:x}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// 将指针移到第一条诊断的下划线上，等到说明和卡片位置上的代码操作到达，并绘制卡片。
pub(super) fn hover_card(app: &mut App) {
    wait_for(app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    // 光标不在诊断处：卡片自行查询代码操作。
    app.jump_to(1, 0, 0);
    paint(app);
    let hit = *app
        .hits
        .lsp_diagnostics
        .iter()
        .find(|hit| !hit.gutter)
        .unwrap();
    app.pointer.cursor_inside = true;
    app.on_mouse_move(hit.rect.x + 2.0, hit.rect.y + hit.rect.h / 2.0);
    let Hover::LspDiagnostic(index) = app.pointer.hover else {
        panic!("{:?}", app.pointer.hover);
    };
    idle(app);
    wait_for(app, |app| {
        app.lsp_pointer_hover().is_some()
            && app
                .lsp_pointer_card(index)
                .is_some_and(|card| app.lsp_quick_fix_ready(&card))
    });
    app.overlays.tooltip.since = Some(Instant::now() - Duration::from_secs(1));
    paint(app);
}

/// 指针所指的诊断与名字的说明合并为一张卡片：诊断在上，「快速修复」在末尾；点「快速修复」
/// 时光标移到诊断处，按类别分组的代码操作菜单直接打开。
#[test]
fn diagnostic_card_merges_hover_and_opens_quick_fixes() {
    let (mut app, dir, _) = ready("lsp-card");
    hover_card(&mut app);
    let Hover::LspDiagnostic(index) = app.pointer.hover else {
        panic!("{:?}", app.pointer.hover);
    };
    let card = app.lsp_pointer_card(index).unwrap().clone();
    assert_eq!(card.entries[0].detail.as_deref(), Some("fake(E0001)"));
    let hit = app.hits.lsp_diagnostic_card.unwrap();
    assert_eq!(app.hits.lsp_card, Some(hit.zone));
    let fix = hit.fix.unwrap();
    assert!(!app.lsp_tip_layout().borrow().rows.is_empty());

    // 级别圆点在第一行，说明的代码在其下，「快速修复」在最后。
    let p = &*app.palette;
    let top = Rect::new(hit.card.x, hit.card.y, hit.card.w, 28.0);
    assert!(count(&app, top, p.error) > 0);
    let middle = Rect::new(hit.card.x, top.bottom(), hit.card.w, fix.y - top.bottom());
    let keyword = p.token(winc_syntax::TokenKind::Keyword);
    assert!(count(&app, middle, keyword) > 0);
    assert!(count(&app, fix, p.accent) > 0);

    // 指针经过小三角所在的一行移到卡片上时，卡片保持显示。
    let line_h = app.fonts.line_height;
    app.on_mouse_move(hit.zone.x + 4.0, hit.zone.y + line_h / 2.0);
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    app.on_mouse_move(fix.x + fix.w / 2.0, fix.y + fix.h / 2.0);
    assert_eq!(app.pointer.hover, Hover::LspDiagnostic(index));
    app.on_mouse_down(MouseButton::Left);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert!(matches!(menu.target, MenuTarget::LspActions));
    assert_eq!(
        app.editor.active().unwrap().selection.range(),
        card.at..card.at
    );
    use MenuCommand::{LspActionGroup as Group, LspApplyAction as Apply};
    assert_eq!(
        menu_commands(&app),
        [
            (Group(0), false),
            (Apply(0), true),
            (Group(1), false),
            (Apply(1), false),
            (Group(2), false),
            (Apply(2), true),
        ]
    );
    assert_eq!(
        app.lsp_action_label(0).title,
        "Replace name with a preferred form"
    );
    let disabled = app.lsp_action_label(1);
    assert_eq!(
        disabled.subtitle.as_deref(),
        Some("Select a complete expression")
    );
    assert_eq!(app.lsp_action_group_label(0).title, t!("lsp-quick-fix"));
    finish_server_fixture(app, dir);
}

/// 截取合并说明与快速修复的诊断卡片、点「快速修复」后的分组菜单、跳转后带「快速修复」的卡片，
/// 以及未使用、弃用的文字和概览标尺上的标记；浅色与深色各一组，深色的文件名以 `-dark` 结尾。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_diagnostic_card() {
    for dark in [false, true] {
        let tag = if dark { "-dark" } else { "" };
        let (mut app, dir, _) = ready("shot-lsp-card");
        use_theme(&mut app, dark);
        hover_card(&mut app);
        shoot(&mut app, &format!("lsp-diagnostic-card{tag}"));
        let fix = app.hits.lsp_diagnostic_card.unwrap().fix.unwrap();
        app.on_mouse_move(fix.x + fix.w / 2.0, fix.y + fix.h / 2.0);
        shoot(&mut app, &format!("lsp-diagnostic-card-fix{tag}"));
        app.on_mouse_down(MouseButton::Left);
        shoot(&mut app, &format!("lsp-quick-fix-menu{tag}"));
        // 跳转到诊断后，光标处的代码操作到达时卡片补上「快速修复」。
        app.dismiss_popup();
        app.jump_to(1, 0, 0);
        app.run_action(crate::keymap::Action::LspNextProblem);
        idle(&mut app);
        wait_for(&mut app, |app| {
            let hint = app.jumps.name_hint.as_ref();
            hint.and_then(|hint| hint.card.as_ref())
                .is_some_and(|card| app.lsp_quick_fix_ready(card))
        });
        shoot(&mut app, &format!("lsp-diagnostic-jump-fix{tag}"));
        finish_server_fixture(app, dir);

        let (mut app, dir) = tagged_app("shot-lsp-tags", 300, dark);
        let doc = app.editor.active_mut().unwrap();
        let mut items = vec![
            item(0, (4, 12), Severity::Hint, UNNECESSARY),
            item(2, (14, 20), Severity::Hint, DEPRECATED),
            item(3, (8, 14), Severity::Warning, UNNECESSARY),
        ];
        for (line, severity) in [(40, Severity::Warning), (41, Severity::Warning)]
            .into_iter()
            .chain([(120, Severity::Warning), (200, Severity::Warning)])
            .chain([
                (90, Severity::Error),
                (200, Severity::Error),
                (260, Severity::Error),
            ])
        {
            items.push(item(line, (0, 2), severity, DiagnosticTags::default()));
        }
        assert!(doc.set_lsp_diagnostics(doc.revision, items));
        shoot(&mut app, &format!("lsp-diagnostic-styles{tag}"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// 诊断卡片的版式：没有小三角，与同一位置的悬停说明位置相同，细边框外沿落在诊断所在行的下边界；
/// 左右内边距相等；首行与「快速修复」一行的中线到卡片上下边的距离相等；分隔线位于上下两行字形框
/// 的正中。浅色与深色配色都检查。
#[test]
fn diagnostic_card_geometry_is_balanced() {
    for dark in [false, true] {
        let (mut app, dir, _) = ready("lsp-card-geometry");
        use_theme(&mut app, dark);
        hover_card(&mut app);
        let hit = app.hits.lsp_diagnostic_card.unwrap();
        let (card, fix) = (hit.card, hit.fix.unwrap());
        let p = &*app.palette;
        let line_h = app.fonts.line_height;
        let (_, anchor) = app.anchor_point(hit.at).unwrap();

        // 卡片的细边框外沿在诊断所在行的下边界，文字与名字左对齐；卡片外没有小三角。
        let (name_x, _) = app.anchor_point(hit.at).unwrap();
        assert_eq!(card.y - 1.0, anchor + line_h);
        assert_eq!(card.x + 12.0, name_x.round());
        assert_eq!(
            hit.zone,
            Rect::new(card.x, card.y - 1.0, card.w, card.h + 2.0)
        );
        let above = Rect::new(name_x - 8.0, anchor + line_h - 6.0, 24.0, 5.0);
        assert_eq!(count(&app, above, p.popup_bg), 0);

        // 左右：级别圆点离左边与快捷键离右边相同，都是 12（误差在一个物理像素内）。
        let bg = pixel(&app, (card.right() - 2.0, fix.y + 2.0));
        // 只取圆角以内的部分。
        let first = Rect::new(card.x, card.y + RADIUS_POPUP, 24.0, 20.0);
        let dot = ink_extent(&app, first, bg, (card.x, card.x + 24.0));
        let footer = fix.inset(0.0, 6.0);
        let key = ink_extent(&app, footer, bg, (card.x + card.w / 2.0, card.right()));
        let (left, right) = (dot.0 - card.x, card.right() - key.1);
        assert!(
            (left - 12.0).abs() <= 0.5 && (right - left).abs() <= 1.0,
            "{left} {right}"
        );

        // 上下：首行的中线（级别圆点的中心）与「快速修复」一行的中线距卡片边缘都是 17。
        let rows = ink_rows(&app, Rect::new(card.x, card.y, 24.0, 28.0), p.error);
        let top = (rows.0 + rows.1) / 2.0 - card.y;
        let bottom = card.bottom() - (fix.y + fix.h / 2.0);
        assert!(
            (top - 17.0).abs() <= 0.5 && bottom == 17.0,
            "{top} {bottom}"
        );

        // 「快速修复」上方的分隔线位于说明末行与「快速修复」的字形框之间的正中。
        let rule = separator_rows(&app, card, fix.y);
        let ui = app.metrics.ui;
        let small = app.fonts.ui_small / app.fonts.ui;
        let text = Rect::new(card.x, fix.y - 9.0 - 18.0, card.w, 18.0);
        let above = ui_baseline(&app, text, app.fonts.ui_small) + ui.descent * small;
        let below = ui_baseline(&app, fix, app.fonts.ui) - ui.ascent;
        let middle = (above + below) / 2.0;
        assert!((rule + 0.5 - middle).abs() <= 0.5, "{rule} {middle}");

        // 同一位置的悬停说明是同一种卡片，位置相同。
        app.on_mouse_move(
            app.layout.editor.right() - 20.0,
            app.layout.editor.bottom() - 20.0,
        );
        app.jump_to(0, 3, 0);
        app.show_lsp_hover();
        wait_for(&mut app, |app| app.lsp_hover_card().is_some());
        paint(&mut app);
        let hover = app.hits.lsp_card.unwrap();
        assert_eq!((hover.x, hover.y), (card.x, card.y));
        finish_server_fixture(app, dir);
    }
}

/// 返回 `row` 内界面文字的基线，算法与绘制界面文字时相同：行的中线下移 x 高度与大写字母高度之和
/// 的四分之一（按字号 `size` 缩放）后取整。
fn ui_baseline(app: &App, row: Rect, size: f32) -> f32 {
    let k = size / app.fonts.ui;
    let center = (app.metrics.ui.x_height + app.metrics.ui.cap_height) * k / 4.0;
    (row.y + row.h / 2.0 + center).round()
}

/// 两个像素的各通道相差是否不超过 `tolerance`。
fn close(a: u32, b: u32, tolerance: u32) -> bool {
    [16, 8, 0]
        .iter()
        .all(|&s| ((a >> s) & 0xff).abs_diff((b >> s) & 0xff) <= tolerance)
}

/// 返回 `rect` 中颜色为 `ink` 的像素所占的行范围（逻辑像素，左闭右开）。
fn ink_rows(app: &App, rect: Rect, ink: Color) -> (f32, f32) {
    let px = 1.0 / SCALE;
    let rows: Vec<f32> = (0..(rect.h * SCALE) as usize)
        .map(|i| rect.y + i as f32 * px)
        .filter(|&y| count(app, Rect::new(rect.x, y, rect.w, px), ink) > 0)
        .collect();
    (rows[0], rows[rows.len() - 1] + px)
}

/// 返回 `row` 中横坐标在 `from..to` 内、与底色像素 `bg` 不同的像素所占的列范围（逻辑像素）。
fn ink_extent(app: &App, row: Rect, bg: u32, (from, to): (f32, f32)) -> (f32, f32) {
    let px = 1.0 / SCALE;
    let cols: Vec<f32> = (0..((to - from) * SCALE) as usize)
        .map(|i| from + i as f32 * px)
        .filter(|&x| {
            (0..(row.h * SCALE) as usize)
                .any(|j| !close(pixel(app, (x + px / 2.0, row.y + j as f32 * px)), bg, 2))
        })
        .collect();
    (cols[0], cols[cols.len() - 1] + px)
}

/// 返回卡片 `card` 中纵坐标 `before` 以上最后一条分隔线的上沿（逻辑像素）。
fn separator_rows(app: &App, card: Rect, before: f32) -> f32 {
    let px = 1.0 / SCALE;
    // 分隔线左右各缩进 10，取其内侧再各让出 1 逻辑像素。
    let inset = 11.0;
    let line = |y: f32| Rect::new(card.x + inset, y, card.w - 2.0 * inset, px);
    let full = ((card.w - 2.0 * inset) * SCALE) as usize;
    let p = &*app.palette;
    let separator = p.popup_bg.mix(p.separator.alpha(1.0), p.separator.a);
    (0..((before - card.y) * SCALE) as usize)
        .map(|i| before - (i + 1) as f32 * px)
        .find(|&y| count(app, line(y), separator) >= full * 9 / 10)
        .map(|y| y - px)
        .unwrap()
}
