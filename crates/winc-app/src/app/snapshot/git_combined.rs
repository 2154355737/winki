//! 合并差异工具栏的跨平台测试。

use winc_i18n::t;

use super::*;
use crate::app::git::combined::CombinedHit;
use crate::keymap::Action;

/// 批量折叠与单个段头共用折叠状态，并尽量将同一文件留在视口顶边。
#[test]
fn combined_toolbar_folds_all_files() {
    let dir = sample_folder("git-combined-fold-files");
    let initialized = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&dir)
        .output()
        .is_ok_and(|output| output.status.success());
    if !initialized {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        eprintln!("跳过：无法初始化 Git 测试仓库");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    for i in 0..16 {
        let text: String = (0..44).map(|row| format!("line {row}\n")).collect();
        std::fs::write(dir.join(format!("file-{i:02}.txt")), text).unwrap();
    }
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::GitModule);
    assert!(app.run_action(Action::GitShowAllChanges));
    paint(&mut app);
    let screenshot = std::env::var_os("WINC_SNAPSHOT_DIR").is_some();
    if screenshot {
        shoot(&mut app, "combined-files-open");
    }
    let button = |app: &App, hit| {
        let rect = app
            .hits
            .combined
            .iter()
            .find(|(_, target)| *target == hit)
            .expect("工具栏或段头可点击")
            .0;
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let position = button(&app, CombinedHit::FoldFiles);
    let header = button(&app, CombinedHit::Header(0));
    click(&mut app, header);
    assert!(app.combined_tab().unwrap().sections[0].folded);
    assert!(!app.combined_files_folded());
    let head = app.combined_heads()[2];
    app.set_active_scroll(head + 1.0);
    paint(&mut app);

    let (x, y) = position;
    app.on_mouse_move(x, y);
    assert_eq!(
        view::tests::tooltip(&app).unwrap().1,
        t!("git-combined-collapse-files")
    );
    click(&mut app, position);
    paint(&mut app);
    assert!(
        app.combined_tab()
            .unwrap()
            .sections
            .iter()
            .all(|s| s.folded)
    );
    assert_eq!(
        app.editor.active().unwrap().scroll_line,
        app.combined_heads()[2]
    );
    let step =
        (app.combined_heads()[3] - app.combined_heads()[2]) * f64::from(app.fonts.line_height);
    assert!((step - f64::from(crate::app::git::combined::SECTION_ROW + 1.0)).abs() < 0.5);
    assert_eq!(
        view::tests::tooltip(&app).unwrap().1,
        t!("git-combined-expand-files")
    );
    if screenshot {
        shoot(&mut app, "combined-files-folded");
    }

    click(&mut app, position);
    assert!(
        app.combined_tab()
            .unwrap()
            .sections
            .iter()
            .all(|s| !s.folded)
    );
    assert_eq!(
        app.editor.active().unwrap().scroll_line,
        app.combined_heads()[2]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
