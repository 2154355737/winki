//! 交互请求通过真实管道的应用测试和手动截图。

use winc_editor::Command;
use winc_syntax::{Token, TokenKind};
use winit::keyboard::NamedKey;

use super::*;
use crate::app::preview::markdown::suggest::Hit;

/// 等到语言服务器完成初始化和文档登记。
fn ready(name: &str) -> (App, PathBuf, PathBuf) {
    let (app, dir, key, trace) = server_app(name, false);
    (attach(app, key), dir, trace)
}

/// 启动服务器，等到文档登记后把光标放在 `main` 之后。
fn attach(mut app: App, key: ServerKey) -> App {
    app.enable_lsp(key);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    app.jump_to(0, 7, 0);
    paint(&mut app);
    app
}

/// 返回解析补全候选时在后台等待 0.5 秒再应答、不阻塞其他请求的服务器脚本。
fn slow_resolve() -> String {
    let reply = r#""// imported\n"}]}'"#;
    SERVER
        .replace(
            "\"completionItem/resolve\"'*)\n            reply",
            "\"completionItem/resolve\"'*)\n            sleep 0.5 && reply",
        )
        .replace(reply, &format!("{reply} &"))
}

/// 推进一次停留计时和相邻的防抖请求。
fn idle(app: &mut App) {
    let now = Instant::now();
    app.lsp_feature_tick(now);
    app.lsp_feature_tick(now + Duration::from_secs(1));
}

/// 确认悬停说明可以通过指针停留和命令显示，代码和说明分别保留。
#[test]
fn lsp_hover_uses_the_pointer_delay_and_formats_markup() {
    let (mut app, dir, _) = ready("lsp-hover");
    app.jump_to(0, 3, 0);
    let (x, y) = app.anchor_point(3).unwrap();
    app.pointer.cursor_inside = true;
    app.on_mouse_move(x + 1.0, y + app.fonts.line_height / 2.0);
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    let (_, lines) = app.lsp_hover_card().unwrap();
    assert_eq!(lines[0].text, "fn main()");
    assert!(lines[0].is_code());
    assert!(lines[1].is_rule());
    assert_eq!(lines[2].text, "Application entry point for main.");
    paint(&mut app);
    app.cursor_left();
    assert!(app.lsp_hover_card().is_none());
    app.show_lsp_hover();
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    finish_server_fixture(app, dir);
}

/// 确认提示卡片的排版跨帧复用，内容不变时不重新排版，强制重排的结果与缓存一致。
#[test]
fn lsp_tip_layout_is_reused_across_frames() {
    let (mut app, dir, _) = ready("lsp-tip-layout");
    app.jump_to(0, 3, 0);
    app.show_lsp_hover();
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    paint(&mut app);
    let rows = app.lsp_tip_layout().borrow().rows.clone();
    assert!(!rows.is_empty());
    // 改写缓存中的宽度作为标记：下一帧复用缓存时该值保持不变。
    app.lsp_tip_layout().borrow_mut().width = -1.0;
    paint(&mut app);
    assert_eq!(app.lsp_tip_layout().borrow().width, -1.0);
    app.lsp_tip_layout().borrow_mut().key = None;
    paint(&mut app);
    {
        let layout = app.lsp_tip_layout().borrow();
        assert_eq!(layout.rows, rows);
        assert!(layout.width > 0.0);
    }
    finish_server_fixture(app, dir);
}

/// 服务器没有定义位置时，沿用文档内的文本定义查找。
#[test]
fn lsp_navigation_falls_back_when_empty() {
    let (mut app, dir, _) = ready("lsp-empty-nav");
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("main(); ".into()));
    app.jump_to(1, 5, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().selection.from() == 3
    });
    finish_server_fixture(app, dir);
}

/// 确认完整补全在继续输入时本地筛选，接受候选后一次撤销全部修改。
#[test]
fn lsp_completion_filters_locally_and_undoes_as_one_edit() {
    let (mut app, dir, trace) = ready("lsp-completion");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    assert_eq!(app.preview.markdown.suggest.hits.len(), 1);
    assert_eq!(
        methods(&trace)
            .iter()
            .filter(|method| *method == "textDocument/completion")
            .count(),
        1
    );
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn mainland(")
    });
    assert!(
        methods(&trace)
            .iter()
            .any(|method| method == "completionItem/resolve")
    );
    app.run(Command::Undo);
    assert!(text(&app).starts_with("fn mainl("));
    finish_server_fixture(app, dir);
}

/// 确认接受候选时立即插入，继续输入之后仍补充解析得到的附加修改。
#[test]
fn lsp_completion_inserts_before_the_resolve_response() {
    let (mut app, dir, _) = ready("lsp-completion-resolve");
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland("));
    // 解析的应答尚未处理时继续输入，附加修改需要映射过这次输入。
    app.run(Command::Insert("(".into()));
    idle(&mut app);
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn mainland((")
    });
    finish_server_fixture(app, dir);
}

/// 确认第一次解析尚未应答时再接受一个候选，两次解析得到的附加修改都会应用。
#[test]
fn lsp_completion_applies_every_pending_resolve() {
    let (app, dir, key, _) = server_app("lsp-completion-resolves", false);
    std::fs::write(&key.program, slow_resolve()).unwrap();
    let mut app = attach(app, key);
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    app.run(Command::Insert("l".into()));
    idle(&mut app);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("main".into()));
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 2);
    paint(&mut app);
    // 第一项是 `main_other`，没有指定编辑范围，替换已输入的前缀。
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    assert!(text(&app).starts_with("fn mainland() {\n    main_otherprintln!"));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\n// imported\nfn mainland() {\n    main_other")
    });
    finish_server_fixture(app, dir);
}

/// 确认候选与已输入的名称相同时，解析得到的附加修改单独撤销，不并入之前的输入。
#[test]
fn lsp_completion_resolve_after_an_unchanged_name_undoes_alone() {
    let (mut app, dir, _) = ready("lsp-completion-unchanged");
    app.run(Command::Insert("_other".into()));
    app.show_lsp_completion();
    wait_for(&mut app, |app| app.preview.markdown.suggest.hits.len() == 1);
    paint(&mut app);
    assert!(app.suggest_key(&winit::keyboard::Key::Named(NamedKey::Tab)));
    wait_for(&mut app, |app| {
        text(app).starts_with("// imported\nfn main_other(")
    });
    app.run(Command::Undo);
    assert!(text(&app).starts_with("fn main_other("));
    finish_server_fixture(app, dir);
}

/// 确认当前签名参数的位置，调用内输入时不闪烁，离开括号后关闭说明。
#[test]
fn lsp_signature_tracks_the_call() {
    let (mut app, dir, _) = ready("lsp-signature");
    open_signature(&mut app);
    let signature = app.lsp_signature_card().unwrap();
    assert_eq!(
        &signature.lines[0].text[signature.parameter.unwrap()],
        "value: i32"
    );
    assert_eq!(signature.lines[1].text, "Value to display");
    // 第 3 行上方放不下卡片：改放在该行下方，不越过文字区域遮挡标签栏。
    let at = signature.at;
    paint(&mut app);
    let card = app.hits.lsp_card.unwrap();
    let (_, y) = app.anchor_point(at).unwrap();
    assert!(card.y >= y + app.fonts.line_height, "{card:?}");
    assert!(card.bottom() <= app.layout.text.bottom(), "{card:?}");
    // 在同一调用内继续输入时，新结果到达之前保留原有内容。
    app.run(Command::Insert("1".into()));
    app.lsp_feature_tick(Instant::now());
    assert!(app.lsp_signature_card().is_some());
    app.jump_to(0, 0, 0);
    idle(&mut app);
    assert!(app.lsp_signature_card().is_none());
    finish_server_fixture(app, dir);
}

/// 确认灯泡占用问题圆点的位置时按该行最严重的诊断着色：第 1 行有错误，灯泡为错误色。
#[test]
fn lsp_code_action_bulb_keeps_the_line_severity() {
    let (mut app, dir, _) = ready("lsp-action-bulb");
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_action_line().is_some());
    paint(&mut app);
    let bulb = app.hits.lsp_actions.unwrap();
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let count = |color: Color| {
        let rows = (bulb.y * SCALE) as usize..(bulb.bottom() * SCALE) as usize;
        let columns = (bulb.x * SCALE) as usize..(bulb.right() * SCALE) as usize;
        let row = |y: usize| &image.pixels[y * image.width as usize..][columns.clone()];
        rows.flat_map(row).filter(|&&px| near(px, color)).count()
    };
    assert!(count(app.palette.error) > 0);
    assert_eq!(count(app.palette.accent), 0);
    finish_server_fixture(app, dir);
}

/// 确认操作先显示优先项，并可延迟解析和应答服务器的工作区编辑请求。
#[test]
fn lsp_code_actions_resolve_and_acknowledge_workspace_edits() {
    let (mut app, dir, trace) = ready("lsp-code-actions");
    show_actions(&mut app);
    // 菜单在光标所在行的下方，菜单项文字与代码的第 0 列对齐，不贴着行号栏。
    paint(&mut app);
    let menu = app.popup().unwrap().levels[0].rect;
    let inset = crate::app::status::breadcrumb::MENU_TITLE_INSET;
    assert_eq!(menu.x + inset, app.layout.text.x + app.text_pad());
    let (_, y) = app
        .anchor_point(app.editor.active().unwrap().selection.head)
        .unwrap();
    assert!(menu.y > y + app.fonts.line_height, "{menu:?}");
    assert_eq!(
        app.lsp_action_label(0).title,
        "Replace name with a preferred form"
    );
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |app| text(app).starts_with("fn fixed("));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":true}"#)
    });
    let calls = methods(&trace);
    assert!(calls.iter().any(|method| method == "codeAction/resolve"));
    assert!(
        calls
            .iter()
            .any(|method| method == "workspace/executeCommand")
    );
    finish_server_fixture(app, dir);
}

/// 确认不带版本的工作区编辑在文档有尚未发送的修改时被拒绝，并向服务器报告失败。
#[test]
fn lsp_unversioned_workspace_edit_requires_synced_document() {
    let (mut app, dir, trace) = ready("lsp-stale-edit");
    show_actions(&mut app);
    app.run_menu_command(MenuCommand::LspApplyAction(0));
    wait_for(&mut app, |_| {
        methods(&trace)
            .iter()
            .any(|method| method == "workspace/executeCommand")
    });
    // 服务器在 0.5 秒后发出编辑；此前插入的内容尚未发送，编辑的范围依据的是旧文本。
    app.jump_to(0, 0, 0);
    app.run(Command::Insert("x".into()));
    std::thread::sleep(Duration::from_secs(1));
    wait_for(&mut app, |_| {
        std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains(r#""id":"apply-1","result":{"applied":false"#)
    });
    assert!(text(&app).starts_with("xfn main("));
    finish_server_fixture(app, dir);
}

/// 确认重命名输入框中的文字与名称左对齐，并使用编辑区的等宽字体：原名与代码中的名称同宽。
#[test]
fn lsp_rename_field_aligns_with_the_name() {
    let (mut app, dir, _) = ready("lsp-rename-field");
    open_rename(&mut app);
    paint(&mut app);
    let (x, _) = app.anchor_point(3).unwrap();
    let cell = app.metrics.cell;
    let view = &app.lsp_rename_field().unwrap().view;
    assert_eq!(view.origin, x);
    let width = view.stops.last().unwrap().1;
    assert!((width - 4.0 * cell).abs() < 0.01, "{width} {cell}");
    finish_server_fixture(app, dir);
}

/// 确认重命名同时修改已打开和未打开的文件，不写回磁盘。
#[test]
fn lsp_rename_opens_modified_files_without_saving() {
    let (mut app, dir, trace) = ready("lsp-rename-symbol");
    use_vscode_keys();
    assert!(editor::navigation::press(
        &mut app,
        &[],
        crate::keymap::KeyCode::F(2)
    ));
    wait_for(&mut app, App::lsp_renaming);
    assert_eq!(app.lsp_rename_field().unwrap().text(), "main");
    app.edit_field(|field| field.insert("renamed"));
    app.submit_lsp_rename();
    wait_for(&mut app, |app| text(app).starts_with("fn renamed("));
    let other = app
        .editor
        .documents
        .iter()
        .find(|doc| doc.path.as_deref() == Some(dir.join("a.txt").as_path()))
        .unwrap();
    assert!(other.is_dirty());
    assert!(
        other
            .text()
            .rope()
            .unwrap()
            .to_string()
            .starts_with("fn renamed(")
    );
    assert!(
        std::fs::read_to_string(dir.join("a.txt"))
            .unwrap()
            .starts_with("fn main(")
    );
    assert!(
        methods(&trace)
            .iter()
            .any(|method| method == "textDocument/prepareRename")
    );
    finish_server_fixture(app, dir);
}

/// 确认文档和范围格式化走现有命令，文档格式化修改可撤销。
#[test]
fn lsp_formatting_uses_the_normal_commands() {
    let (mut app, dir, trace) = ready("lsp-formatting");
    app.format_active();
    wait_for(&mut app, |app| text(app).starts_with("fn pretty_main("));
    app.run(Command::Undo);
    assert!(text(&app).starts_with("fn main("));
    app.jump_to(0, 3, 4);
    app.format_selection();
    wait_for(&mut app, |app| text(app).starts_with("fn pretty_main("));
    let calls = methods(&trace);
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/formatting")
    );
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/rangeFormatting")
    );
    finish_server_fixture(app, dir);
}

/// 确认先查询可见行，全文结果随后用于增量请求。
#[test]
fn lsp_semantic_tokens_refresh_using_delta() {
    let (mut app, dir, trace) = ready("lsp-semantic");
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Variable));
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token(&app), Some(TokenKind::Variable));
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Function));
    let calls = methods(&trace);
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/range")
    );
    assert!(
        calls
            .iter()
            .any(|method| method == "textDocument/semanticTokens/full/delta")
    );
    finish_server_fixture(app, dir);
}

/// 确认新结果到达之前，旧标记随编辑平移，只有编辑所在的行退回词法颜色。
#[test]
fn lsp_semantic_tokens_follow_edits_until_refreshed() {
    let (mut app, dir, _) = ready("lsp-semantic-shift");
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(0, 0, 0);
    app.run(Command::Insert("\n".into()));
    assert_eq!(token_at(&app, 0), None);
    assert_eq!(token_at(&app, 1), Some(TokenKind::Variable));
    // 修改位于标记之前的同一行时，该行的标记不再可用。
    app.jump_to(1, 1, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token_at(&app, 1), None);
    finish_server_fixture(app, dir);
}

/// 确认符号列表和粘滞滚动共用同一份服务器符号缓存。
#[test]
fn lsp_symbols_feed_the_picker_and_sticky_ranges() {
    let (mut app, dir, _) = ready("lsp-symbols");
    show_symbols(&mut app);
    // 列表的图标列画出与大纲相同的种类图标：函数为函数色的立方体。
    paint(&mut app);
    let row = PickerParts::new(app.layout.picker).row(0, 0.0);
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let x0 = ((row.x + crate::app::PICKER_ICON_X) * SCALE) as usize;
    let x1 = x0 + (crate::icons::FILE_WIDTH * SCALE) as usize;
    let icon = ((row.y * SCALE) as usize..(row.bottom() * SCALE) as usize)
        .flat_map(|y| &image.pixels[y * image.width as usize..][x0..x1])
        .filter(|&&px| near(px, app.palette.syntax_function))
        .count();
    assert!(icon > 0);
    let doc = app.editor.active().unwrap();
    let scopes = app.lsp_sticky(doc, &[1, 2], false, 2).unwrap();
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].start, 0);
    assert_eq!(scopes[0].end, Some(2));
    finish_server_fixture(app, dir);
}

/// 截取带有代码和普通说明的悬停提示。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_hover() {
    let (mut app, dir, _) = ready("shot-lsp-hover");
    app.jump_to(0, 3, 0);
    app.show_lsp_hover();
    wait_for(&mut app, |app| app.lsp_hover_card().is_some());
    shoot(&mut app, "lsp-hover");
    finish_server_fixture(app, dir);
}

/// 截取带类别图标和签名说明的补全卡片。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_completion() {
    let (mut app, dir, _) = ready("shot-lsp-completion");
    app.show_lsp_completion();
    wait_for(&mut app, |app| {
        matches!(
            app.preview.markdown.suggest.hits.first(),
            Some(Hit::LanguageServer(..))
        )
    });
    shoot(&mut app, "lsp-completion");
    finish_server_fixture(app, dir);
}

/// 截取强调活动参数的签名提示。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_signature() {
    let (mut app, dir, _) = ready("shot-lsp-signature");
    open_signature(&mut app);
    shoot(&mut app, "lsp-signature");
    finish_server_fixture(app, dir);
}

/// 截取编辑区行号栏的快速修复灯泡和操作菜单。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_code_actions() {
    let (mut app, dir, _) = ready("shot-lsp-code-actions");
    idle(&mut app);
    wait_for(&mut app, |app| app.lsp_action_line().is_some());
    shoot(&mut app, "lsp-code-action-bulb");
    show_actions(&mut app);
    shoot(&mut app, "lsp-code-action-menu");
    finish_server_fixture(app, dir);
}

/// 截取名称处预填原名的输入框。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_rename() {
    let (mut app, dir, _) = ready("shot-lsp-rename");
    open_rename(&mut app);
    shoot(&mut app, "lsp-rename-inline");
    finish_server_fixture(app, dir);
}

/// 截取服务器格式化后仍可编辑的文档。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_format() {
    let (mut app, dir, _) = ready("shot-lsp-format");
    app.format_active();
    wait_for(&mut app, |app| text(app).starts_with("fn pretty_main("));
    shoot(&mut app, "lsp-format");
    finish_server_fixture(app, dir);
}

/// 截取带语义标记的正常编辑区。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_semantic_highlighting() {
    let (mut app, dir, _) = ready("shot-lsp-semantic");
    idle(&mut app);
    wait_for(&mut app, |app| token(app).is_some());
    shoot(&mut app, "lsp-semantic-highlighting");
    finish_server_fixture(app, dir);
}

/// 截取服务器提供的符号列表和大纲。
#[test]
#[ignore = "截图，手动运行"]
fn snapshot_lsp_document_symbols() {
    let (mut app, dir, _) = ready("shot-lsp-symbols");
    show_symbols(&mut app);
    shoot(&mut app, "lsp-document-symbols");
    app.close_picker();
    app.show_outline();
    app.sync_outline(Instant::now() + Duration::from_secs(1));
    shoot(&mut app, "lsp-outline-symbols");
    crate::app::scroll::set_scroll_line(app.editor.active_mut().unwrap(), 1.25);
    shoot(&mut app, "lsp-sticky-symbols");
    finish_server_fixture(app, dir);
}

/// 输入左括号并等到签名可绘制。
fn open_signature(app: &mut App) {
    app.jump_to(1, 0, 0);
    app.run(Command::Insert("\n    main\n".into()));
    app.jump_to(2, 8, 0);
    idle(app);
    app.run(Command::Insert("(".into()));
    idle(app);
    wait_for(app, |app| app.lsp_signature_card().is_some());
}

/// 通过实际命令显示快速修复菜单。
fn show_actions(app: &mut App) {
    app.show_lsp_actions();
    wait_for(app, |app| app.overlays.context_menu.is_some());
}

/// 通过实际命令请求准备重命名，并等到输入框打开。
fn open_rename(app: &mut App) {
    app.show_lsp_rename();
    wait_for(app, App::lsp_renaming);
}

/// 打开现有符号列表，并等到服务器返回结果。
fn show_symbols(app: &mut App) {
    app.open_symbols();
    wait_for(app, |app| {
        app.overlays.picker.symbols.as_ref().is_some_and(|list| {
            list.items
                .first()
                .is_some_and(|item| item.name == "Server symbol")
        })
    });
}

/// 返回第一行的第一个语义标记类别。
fn token(app: &App) -> Option<TokenKind> {
    token_at(app, 0)
}

/// 返回第 `line` 行的第一个语义标记类别。
fn token_at(app: &App, line: usize) -> Option<TokenKind> {
    let doc = app.editor.active().unwrap();
    let mut tokens: Vec<Token> = Vec::new();
    app.lsp_highlight_line(doc, line, 0, 12, &mut tokens, &mut Vec::new());
    tokens.first().map(|token| token.kind)
}

/// 返回当前测试文档的全文。
fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}
