//! 按外观分组的主题列表。

use std::borrow::Cow;
use std::rc::Rc;

use winc_i18n::t;

use super::*;

/// 主题的配置标识及其共享配色。
#[derive(Debug)]
pub struct ThemeEntry {
    /// 配置文件中的主题 id（如 `winc-night`）。
    pub id: Cow<'static, str>,
    /// 主题的配色。
    pub palette: Rc<Palette>,
}

impl ThemeEntry {
    /// 返回设置里显示的主题名。
    pub fn name(&self) -> &str {
        match self.id.as_ref() {
            "winc-day" => t!("settings-theme-name-winc-day"),
            "winc-paper" => t!("settings-theme-name-winc-paper"),
            "sky" => t!("settings-theme-name-sky"),
            "paper" => t!("settings-theme-name-paper"),
            "vermilion" => t!("settings-theme-name-vermilion"),
            "mist" => t!("settings-theme-name-mist"),
            "veil-snow" => t!("settings-theme-name-veil-snow"),
            "veil-linen" => t!("settings-theme-name-veil-linen"),
            "winc-night" => t!("settings-theme-name-winc-night"),
            "winc-slate" => t!("settings-theme-name-winc-slate"),
            "ink" => t!("settings-theme-name-ink"),
            "ember" => t!("settings-theme-name-ember"),
            "midnight" => t!("settings-theme-name-midnight"),
            "dusk" => t!("settings-theme-name-dusk"),
            "veil-night" => t!("settings-theme-name-veil-night"),
            "veil-umber" => t!("settings-theme-name-veil-umber"),
            id => id,
        }
    }
}

fn entry(id: &'static str, palette: &Palette) -> ThemeEntry {
    ThemeEntry {
        id: Cow::Borrowed(id),
        palette: Rc::new(palette.clone()),
    }
}

/// 浅色和深色主题的有序列表，每组的首项为默认主题。
#[derive(Debug)]
pub struct Themes {
    light: Vec<ThemeEntry>,
    dark: Vec<ThemeEntry>,
}

impl Themes {
    /// 构建内置主题列表。每组先列出 Winc 系列，最后列出为背景图设计的「幕」系列。
    pub fn built_in() -> Self {
        Self {
            light: vec![
                entry("winc-day", &WINC_DAY),
                entry("winc-paper", &WINC_PAPER),
                entry("sky", &LIGHT),
                entry("paper", &PAPER),
                entry("vermilion", &VERMILION),
                entry("mist", &MIST),
                entry("veil-snow", &VEIL_SNOW),
                entry("veil-linen", &VEIL_LINEN),
            ],
            dark: vec![
                entry("winc-night", &WINC_NIGHT),
                entry("winc-slate", &WINC_SLATE),
                entry("ink", &DARK),
                entry("ember", &EMBER),
                entry("midnight", &MIDNIGHT),
                entry("dusk", &DUSK),
                entry("veil-night", &VEIL_NIGHT),
                entry("veil-umber", &VEIL_UMBER),
            ],
        }
    }

    /// 返回对应外观的主题列表。
    pub fn list(&self, dark: bool) -> &[ThemeEntry] {
        if dark { &self.dark } else { &self.light }
    }

    /// 返回指定主题在列表中的位置。配置未指定或列表中没有该标识时返回 0。
    pub fn index(&self, dark: bool, id: Option<&str>) -> usize {
        id.and_then(|id| self.list(dark).iter().position(|theme| theme.id == id))
            .unwrap_or(0)
    }
}
