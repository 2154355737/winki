//! `gnome` 的测试：`button-layout` 的解析。

use super::*;

use WindowControl::{Close, Maximize, Minimize};

/// 按冒号前左、冒号后右、各自从左到右的排布。
fn layout(left: &[WindowControl], right: &[WindowControl]) -> WindowControls {
    WindowControls {
        left: left.to_vec(),
        right: right.to_vec(),
    }
}

#[test]
fn the_default_gnome_layout_puts_every_button_on_the_right() {
    assert_eq!(
        layout_of("appmenu:minimize,maximize,close"),
        Some(layout(&[], &[Minimize, Maximize, Close]))
    );
}

#[test]
fn buttons_before_the_colon_go_on_the_left_in_their_order() {
    assert_eq!(
        layout_of("close,minimize,maximize:"),
        Some(layout(&[Close, Minimize, Maximize], &[]))
    );
}

#[test]
fn buttons_can_be_split_between_the_two_ends() {
    assert_eq!(
        layout_of("close:minimize,maximize"),
        Some(layout(&[Close], &[Minimize, Maximize]))
    );
}

#[test]
fn a_layout_may_leave_buttons_out() {
    assert_eq!(layout_of("appmenu:close"), Some(layout(&[], &[Close])));
    assert_eq!(layout_of("close:"), Some(layout(&[Close], &[])));
}

#[test]
fn tokens_drawn_by_the_theme_are_skipped() {
    assert_eq!(
        layout_of("appmenu,spacer:minimize,icon,close"),
        Some(layout(&[], &[Minimize, Close]))
    );
}

#[test]
fn a_button_written_on_both_ends_is_shown_once() {
    assert_eq!(
        layout_of("close:close,minimize"),
        Some(layout(&[Close], &[Minimize]))
    );
}

#[test]
fn a_layout_without_a_button_on_either_end_is_not_used() {
    assert_eq!(layout_of("appmenu:"), None);
    assert_eq!(layout_of(":"), None);
    assert_eq!(layout_of(""), None);
}

#[test]
fn a_layout_without_the_colon_is_not_used() {
    assert_eq!(layout_of("minimize,maximize,close"), None);
    assert_eq!(layout_of("appmenu"), None);
}
