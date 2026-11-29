//! 按外观分组的主题列表。

use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;

use winc_i18n::t;

use super::*;

/// 主题的配置标识及其共享配色。
#[derive(Debug, PartialEq)]
pub struct ThemeEntry<P = Rc<Palette>> {
    /// 配置文件中的主题 id（如 `winc-night`）。
    pub id: Cow<'static, str>,
    /// 主题的配色。
    pub palette: P,
    display_name: Option<String>,
}

impl<P> ThemeEntry<P> {
    /// 返回设置里显示的主题名。
    pub fn name(&self) -> &str {
        self.display_name.as_deref().unwrap_or_else(|| {
            BuiltIn::by_id(&self.id).map_or(self.id.as_ref(), |theme| (theme.name)())
        })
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
#[derive(Debug, PartialEq)]
pub struct Themes<P = Rc<Palette>> {
    light: Vec<ThemeEntry<P>>,
    dark: Vec<ThemeEntry<P>>,
}

#[cfg(test)]
impl Themes {
    /// 构建内置主题列表。每组先列出 Winc 系列，最后列出为背景图设计的「幕」系列。
    pub fn built_in() -> Self {
        Self::built_in_with_palettes()
    }
}

impl<P: From<Palette>> Themes<P> {
    fn built_in_with_palettes() -> Self {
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
                palette: theme.palette.clone().into(),
                display_name: None,
            });
        }
        themes
    }

    /// 读取主题目录中的 JSON 文件，在每组内置主题之后按标识追加用户主题。
    ///
    /// 目录不存在时只返回内置主题。读取及解析问题随列表返回。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：用户主题存放在本机的配置目录"
    )]
    pub fn load(dir: Option<&Path>) -> (Self, Vec<String>) {
        let mut themes = Self::built_in_with_palettes();
        let mut problems = Vec::new();
        let Some(dir) = dir else {
            return (themes, problems);
        };
        let read_problem = |path: &Path, error: io::Error| {
            let message = t!("config-custom-theme-read-failed", error = error.to_string());
            format!("{}: {message}", path.display())
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return (themes, problems),
            Err(error) => return (themes, vec![read_problem(dir, error)]),
        };
        let mut custom = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    problems.push(read_problem(dir, error));
                    continue;
                }
            };
            let path = entry.path();
            if path.extension() != Some("json".as_ref()) {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_file() => {}
                Ok(_) => continue,
                Err(error) => {
                    problems.push(read_problem(&path, error));
                    continue;
                }
            }
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                let message = t!("config-custom-theme-invalid-id");
                problems.push(format!("{}: {message}", path.display()));
                continue;
            };
            if BuiltIn::by_id(id).is_some() {
                let message = t!("config-custom-theme-built-in-id");
                problems.push(format!("{}: {message}", path.display()));
                continue;
            }
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    problems.push(read_problem(&path, error));
                    continue;
                }
            };
            match super::custom::parse_theme(id, &text) {
                Ok((theme, warnings)) => {
                    problems.extend(
                        warnings
                            .into_iter()
                            .map(|warning| format!("{}: {warning}", path.display())),
                    );
                    custom.push(theme);
                }
                Err(message) => problems.push(format!("{}: {message}", path.display())),
            }
        }
        custom.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        for theme in custom {
            let list = if theme.dark {
                &mut themes.dark
            } else {
                &mut themes.light
            };
            list.push(ThemeEntry {
                id: Cow::Owned(theme.id),
                palette: theme.palette.into(),
                display_name: Some(theme.name),
            });
        }
        (themes, problems)
    }
}

impl<P> Themes<P> {
    /// 返回对应外观的主题列表。
    pub fn list(&self, dark: bool) -> &[ThemeEntry<P>] {
        if dark { &self.dark } else { &self.light }
    }

    /// 返回指定主题在列表中的位置。配置未指定或列表中没有该标识时返回 0。
    pub fn index(&self, dark: bool, id: Option<&str>) -> usize {
        id.and_then(|id| self.list(dark).iter().position(|theme| theme.id == id))
            .unwrap_or(0)
    }
}

impl Themes<Palette> {
    /// 将后台加载的配色转换成窗口可共享的引用。
    pub(crate) fn into_shared(self) -> Themes {
        let share = |entries: Vec<ThemeEntry<Palette>>| {
            entries
                .into_iter()
                .map(|entry| ThemeEntry {
                    id: entry.id,
                    palette: Rc::new(entry.palette),
                    display_name: entry.display_name,
                })
                .collect()
        };
        Themes {
            light: share(self.light),
            dark: share(self.dark),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("winc-themes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ids(themes: &Themes, dark: bool) -> Vec<&str> {
        themes
            .list(dark)
            .iter()
            .map(|entry| entry.id.as_ref())
            .collect()
    }

    #[test]
    fn a_missing_theme_directory_keeps_the_built_ins() {
        let dir = test_dir("missing");
        let (themes, problems) = Themes::load(Some(&dir.join("missing")));
        fs::remove_dir_all(dir).unwrap();
        let built_in = Themes::built_in();
        assert_eq!(ids(&themes, false), ids(&built_in, false));
        assert_eq!(ids(&themes, true), ids(&built_in, true));
        assert!(problems.is_empty());
    }

    #[test]
    fn user_themes_follow_the_built_ins_in_id_order() {
        let dir = test_dir("mixed");
        for (file, text) in [
            ("light-extra.json", "{}"),
            ("light.json", r#"{"name":"Custom light"}"#),
            ("dark-extra.json", r#"{"dark":true}"#),
            ("dark.json", r#"{"dark":true}"#),
            ("broken.json", "{"),
            ("ember.json", "{}"),
            ("ignored.txt", "{"),
        ] {
            fs::write(dir.join(file), text).unwrap();
        }
        let subdir = dir.join("nested.json");
        fs::create_dir(&subdir).unwrap();
        fs::write(subdir.join("nested.json"), "{}").unwrap();
        let (themes, problems) = Themes::load(Some(&dir));
        fs::remove_dir_all(&dir).unwrap();

        let built_in = Themes::built_in();
        let mut light = ids(&built_in, false);
        light.extend(["light", "light-extra"]);
        let mut dark = ids(&built_in, true);
        dark.extend(["dark", "dark-extra"]);
        assert_eq!(ids(&themes, false), light);
        assert_eq!(ids(&themes, true), dark);
        assert_eq!(
            themes.list(false)[themes.index(false, Some("light"))].name(),
            "Custom light"
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
        for file in ["broken.json", "ember.json"] {
            let prefix = format!("{}: ", dir.join(file).display());
            assert!(problems.iter().any(|problem| problem.starts_with(&prefix)));
        }
    }
}
