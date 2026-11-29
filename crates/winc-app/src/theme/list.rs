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
        BuiltIn::by_id(&self.id).map_or(self.id.as_ref(), |theme| (theme.name)())
    }
}

/// 内置主题的基本颜色、配色调整和显示名称。
pub(super) struct BuiltIn {
    id: &'static str,
    pub(super) tokens: Tokens,
    adjust: Option<fn(Palette) -> Palette>,
    pub(super) palette: &'static Palette,
    name: fn() -> &'static str,
}

impl BuiltIn {
    const fn new(
        id: &'static str,
        tokens: Tokens,
        adjust: Option<fn(Palette) -> Palette>,
        palette: &'static Palette,
        name: fn() -> &'static str,
    ) -> Self {
        Self {
            id,
            tokens,
            adjust,
            palette,
            name,
        }
    }

    /// 按配置标识查找内置主题。
    pub(super) fn by_id(id: &str) -> Option<&'static Self> {
        BUILT_INS.iter().find(|theme| theme.id == id)
    }

    /// 返回对应外观的首个内置主题。
    pub(super) fn default_for(dark: bool) -> &'static Self {
        BUILT_INS
            .iter()
            .find(|theme| theme.tokens.dark == dark)
            .expect("每种外观都应包含内置主题")
    }

    /// 从给定的基本颜色生成配色，再应用此主题的调整。
    pub(super) fn build(&self, tokens: Tokens) -> Palette {
        let palette = Palette::build(tokens);
        match self.adjust {
            Some(adjust) => adjust(palette),
            None => palette,
        }
    }
}

static BUILT_INS: [BuiltIn; 16] = [
    BuiltIn::new("winc-day", WINC_DAY_TOKENS, None, &WINC_DAY, || {
        t!("settings-theme-name-winc-day")
    }),
    BuiltIn::new("winc-paper", WINC_PAPER_TOKENS, None, &WINC_PAPER, || {
        t!("settings-theme-name-winc-paper")
    }),
    BuiltIn::new("sky", LIGHT_TOKENS, Some(adjust_light), &LIGHT, || {
        t!("settings-theme-name-sky")
    }),
    BuiltIn::new("paper", PAPER_TOKENS, None, &PAPER, || {
        t!("settings-theme-name-paper")
    }),
    BuiltIn::new("vermilion", VERMILION_TOKENS, None, &VERMILION, || {
        t!("settings-theme-name-vermilion")
    }),
    BuiltIn::new("mist", MIST_TOKENS, None, &MIST, || {
        t!("settings-theme-name-mist")
    }),
    BuiltIn::new("veil-snow", VEIL_SNOW_TOKENS, None, &VEIL_SNOW, || {
        t!("settings-theme-name-veil-snow")
    }),
    BuiltIn::new("veil-linen", VEIL_LINEN_TOKENS, None, &VEIL_LINEN, || {
        t!("settings-theme-name-veil-linen")
    }),
    BuiltIn::new("winc-night", WINC_NIGHT_TOKENS, None, &WINC_NIGHT, || {
        t!("settings-theme-name-winc-night")
    }),
    BuiltIn::new("winc-slate", WINC_SLATE_TOKENS, None, &WINC_SLATE, || {
        t!("settings-theme-name-winc-slate")
    }),
    BuiltIn::new("ink", DARK_TOKENS, None, &DARK, || {
        t!("settings-theme-name-ink")
    }),
    BuiltIn::new("ember", EMBER_TOKENS, Some(adjust_ember), &EMBER, || {
        t!("settings-theme-name-ember")
    }),
    BuiltIn::new("midnight", MIDNIGHT_TOKENS, None, &MIDNIGHT, || {
        t!("settings-theme-name-midnight")
    }),
    BuiltIn::new("dusk", DUSK_TOKENS, None, &DUSK, || {
        t!("settings-theme-name-dusk")
    }),
    BuiltIn::new("veil-night", VEIL_NIGHT_TOKENS, None, &VEIL_NIGHT, || {
        t!("settings-theme-name-veil-night")
    }),
    BuiltIn::new("veil-umber", VEIL_UMBER_TOKENS, None, &VEIL_UMBER, || {
        t!("settings-theme-name-veil-umber")
    }),
];

/// 浅色和深色主题的有序列表，每组的首项为默认主题。
#[derive(Debug)]
pub struct Themes {
    light: Vec<ThemeEntry>,
    dark: Vec<ThemeEntry>,
}

impl Themes {
    /// 构建内置主题列表。每组先列出 Winc 系列，最后列出为背景图设计的「幕」系列。
    pub fn built_in() -> Self {
        let mut themes = Self {
            light: Vec::new(),
            dark: Vec::new(),
        };
        for theme in &BUILT_INS {
            let list = if theme.tokens.dark {
                &mut themes.dark
            } else {
                &mut themes.light
            };
            list.push(ThemeEntry {
                id: Cow::Borrowed(theme.id),
                palette: Rc::new(theme.palette.clone()),
            });
        }
        themes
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
