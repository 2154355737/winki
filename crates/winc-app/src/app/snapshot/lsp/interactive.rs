//! 交互请求通过真实管道的应用测试和手动截图。

use winc_editor::Command;
use winc_syntax::{Token, TokenKind};
use winit::keyboard::NamedKey;

use super::*;
use crate::app::preview::markdown::suggest::Hit;

/// 等到语言服务器完成初始化和文档登记。
fn ready(name: &str) -> (App, PathBuf, PathBuf) {
    let (mut app, dir, key, trace) = server_app(name, false);
    app.enable_lsp(key);
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    app.jump_to(0, 7, 0);
    paint(&mut app);
    (app, dir, trace)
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

/// 确认当前签名参数的位置，离开括号后关闭说明。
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
    app.jump_to(0, 0, 0);
    idle(&mut app);
    assert!(app.lsp_signature_card().is_none());
    finish_server_fixture(app, dir);
}

/// 确认操作先显示优先项，并可延迟解析和应答服务器的工作区编辑请求。
#[test]
fn lsp_code_actions_resolve_and_acknowledge_workspace_edits() {
    let (mut app, dir, trace) = ready("lsp-code-actions");
    show_actions(&mut app);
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

/// 确认先查询可见行，全文结果随后用于增量请求。编辑后旧着色失效。
#[test]
fn lsp_semantic_tokens_refresh_using_delta() {
    let (mut app, dir, trace) = ready("lsp-semantic");
    idle(&mut app);
    wait_for(&mut app, |app| token(app) == Some(TokenKind::Variable));
    wait_for(&mut app, |app| app.lsp_full_semantic_is_current());
    app.jump_to(1, 4, 0);
    app.run(Command::Insert("x".into()));
    assert_eq!(token(&app), None);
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

/// 确认符号列表和粘滞滚动共用同一份服务器符号缓存。
#[test]
fn lsp_symbols_feed_the_picker_and_sticky_ranges() {
    let (mut app, dir, _) = ready("lsp-symbols");
    show_symbols(&mut app);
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

/// 返回当前可见行的第一个语义标记类别。
fn token(app: &App) -> Option<TokenKind> {
    let doc = app.editor.active().unwrap();
    let mut tokens: Vec<Token> = Vec::new();
    app.lsp_highlight_line(doc, 0, 0, 12, &mut tokens, &mut Vec::new());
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
