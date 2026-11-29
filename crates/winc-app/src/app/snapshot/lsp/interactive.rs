//! 交互请求通过真实管道的应用测试和手动截图。

use winc_editor::Command;

use super::*;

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

/// 通过实际命令显示快速修复菜单。
fn show_actions(app: &mut App) {
    app.show_lsp_actions();
    wait_for(app, |app| app.overlays.context_menu.is_some());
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
