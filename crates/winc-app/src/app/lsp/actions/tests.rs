//! 代码操作分组、排序和菜单结构的测试。

use super::*;

/// 返回类别为 `kind`、优先标志为 `preferred`、不可用原因为 `disabled` 的操作。
fn action(title: &str, kind: Option<&str>, preferred: bool, disabled: Option<&str>) -> CodeAction {
    let mut action = CodeAction::default();
    action.title = title.into();
    action.kind = kind.map(Into::into);
    action.preferred = preferred;
    action.disabled = disabled.map(Into::into);
    action
}

#[test]
fn groups_follow_the_kind_hierarchy() {
    let group = |kind| ActionGroup::of(&action("a", kind, false, None));
    assert_eq!(group(Some("quickfix")), ActionGroup::QuickFix);
    assert_eq!(group(Some("quickfix.import")), ActionGroup::QuickFix);
    assert_eq!(group(Some("refactor.extract")), ActionGroup::Refactor);
    assert_eq!(group(Some("refactoring")), ActionGroup::Other);
    assert_eq!(group(Some("source.organizeImports")), ActionGroup::Other);
    assert_eq!(group(Some("")), ActionGroup::Other);
    assert_eq!(group(None), ActionGroup::Other);
}

/// 快速修复在前、重构其次、其他最后；组内优先操作在前，其余保持服务器的顺序。
#[test]
fn actions_sort_by_group_then_preference() {
    let mut actions = vec![
        action("organize", Some("source.organizeImports"), false, None),
        action(
            "extract",
            Some("refactor.extract"),
            false,
            Some("Select an expression"),
        ),
        action("fix b", Some("quickfix"), false, None),
        action("inline", Some("refactor.inline"), false, None),
        action("fix a", Some("quickfix"), true, None),
        action("plain", None, false, None),
    ];
    sort_actions(&mut actions);
    let titles: Vec<_> = actions.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(
        titles,
        ["fix a", "fix b", "extract", "inline", "organize", "plain"]
    );
    use MenuCommand::{LspActionGroup as Group, LspApplyAction as Apply};
    let menu: Vec<_> = action_menu(&actions)
        .into_iter()
        .map(|entry| match entry {
            MenuEntry::Item(command, enabled) => Some((command, enabled)),
            _ => None,
        })
        .collect();
    assert_eq!(
        menu,
        [
            Some((Group(0), false)),
            Some((Apply(0), true)),
            Some((Apply(1), true)),
            None,
            Some((Group(2), false)),
            Some((Apply(2), false)),
            Some((Apply(3), true)),
            None,
            Some((Group(4), false)),
            Some((Apply(4), true)),
            Some((Apply(5), true)),
        ]
    );
}

/// 只有一组时不加组名。
#[test]
fn a_single_group_has_no_title() {
    let actions = [action("fix", Some("quickfix"), false, None)];
    assert!(matches!(
        &action_menu(&actions)[..],
        [MenuEntry::Item(MenuCommand::LspApplyAction(0), true)]
    ));
}
