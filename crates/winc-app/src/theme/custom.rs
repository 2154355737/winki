//! 用户主题的 JSONC 解析和配色构建。

use winc_config::Json;
use winc_i18n::t;

use super::list::BuiltIn;
use super::{Color, Palette, Tokens};

/// 用户主题的标识、显示名、外观及配色。
#[derive(Debug)]
pub(super) struct UserTheme {
    /// 文件名去掉扩展名后的标识。
    pub(super) id: String,
    /// 主题的显示名称。
    pub(super) name: String,
    /// 是否为深色主题。
    pub(super) dark: bool,
    /// 构建完成的配色。
    pub(super) palette: Palette,
}

/// 解析用户主题，返回配色和被忽略的设置所对应的提示。
///
/// # Errors
///
/// 文本不是有效的 JSONC 或顶层不是对象时返回错误。
pub(super) fn parse_theme(id: &str, text: &str) -> Result<(UserTheme, Vec<String>), String> {
    let (root, _) =
        Json::parse_jsonc(text).ok_or_else(|| t!("config-custom-theme-invalid-json"))?;
    let fields = root
        .as_object()
        .ok_or_else(|| t!("config-custom-theme-root-not-object"))?;
    let mut problems = Vec::new();
    let mut name = id;
    let mut base = None;
    let mut dark = None;
    let mut tinted_tab = None;

    for (key, value) in fields {
        match key.as_str() {
            "name" => match value.as_str() {
                Some(value) => name = value,
                None => problems.push(t!("config-not-string", name = key.as_str())),
            },
            "base" => match value.as_str() {
                Some(value) => {
                    base = BuiltIn::by_id(value);
                    if base.is_none() {
                        problems.push(t!("config-custom-theme-unknown-base", value = value));
                    }
                }
                None => problems.push(t!("config-not-string", name = key.as_str())),
            },
            "dark" | "tintedTab" => match value.as_bool() {
                Some(value) if key == "dark" => dark = Some(value),
                Some(value) => tinted_tab = Some(value),
                None => problems.push(t!("config-not-bool", name = key.as_str())),
            },
            "colors" => {}
            _ => problems.push(t!("config-unknown-key", key = key.as_str())),
        }
    }

    let dark = dark.unwrap_or_else(|| base.is_some_and(|base| base.tokens.dark));
    let base = base.unwrap_or_else(|| BuiltIn::default_for(dark));
    let mut tokens = base.tokens;
    tokens.dark = dark;
    if let Some(tinted_tab) = tinted_tab {
        tokens.tinted_tab = tinted_tab;
    }
    if let Some(colors) = fields.get("colors") {
        apply_colors(&mut tokens, colors, &mut problems);
    }

    let palette = if dark == base.tokens.dark {
        base.build(tokens)
    } else {
        Palette::build(tokens)
    };
    Ok((
        UserTheme {
            id: id.to_owned(),
            name: name.to_owned(),
            dark,
            palette,
        },
        problems,
    ))
}

fn apply_colors(tokens: &mut Tokens, value: &Json, problems: &mut Vec<String>) {
    let Some(fields) = value.as_object() else {
        problems.push(t!("config-not-object", name = "colors"));
        return;
    };
    for (key, value) in fields {
        let path = format!("colors.{key}");
        let mut apply = |target| apply_color(target, value, &path, problems);
        match key.as_str() {
            "frame" => apply(&mut tokens.frame),
            "card" => apply(&mut tokens.card),
            "popup" => apply(&mut tokens.popup),
            "text" => apply(&mut tokens.text),
            "textMuted" => apply(&mut tokens.text_muted),
            "textDim" => apply(&mut tokens.text_dim),
            "accent" => apply(&mut tokens.accent),
            "accentFill" => apply(&mut tokens.accent_fill),
            "selection" => apply(&mut tokens.selection),
            "error" => apply(&mut tokens.error),
            "warning" => apply(&mut tokens.warning),
            "gutter" => apply_group(
                &mut tokens.gutter,
                ["normal", "current"],
                value,
                &path,
                problems,
            ),
            "git" => apply_group(
                &mut tokens.git,
                ["modified", "added", "deleted", "conflict"],
                value,
                &path,
                problems,
            ),
            "syntax" => apply_group(
                &mut tokens.syntax,
                [
                    "text",
                    "keyword",
                    "type",
                    "string",
                    "number",
                    "comment",
                    "function",
                    "decorator",
                    "property",
                ],
                value,
                &path,
                problems,
            ),
            "ansi" => apply_group(
                &mut tokens.ansi,
                [
                    "black",
                    "red",
                    "green",
                    "yellow",
                    "blue",
                    "magenta",
                    "cyan",
                    "white",
                    "brightBlack",
                    "brightRed",
                    "brightGreen",
                    "brightYellow",
                    "brightBlue",
                    "brightMagenta",
                    "brightCyan",
                    "brightWhite",
                ],
                value,
                &path,
                problems,
            ),
            _ => problems.push(t!("config-unknown-key", key = path)),
        }
    }
}

fn apply_group<const N: usize>(
    targets: &mut [Color; N],
    names: [&str; N],
    value: &Json,
    path: &str,
    problems: &mut Vec<String>,
) {
    let Some(fields) = value.as_object() else {
        problems.push(t!("config-not-object", name = path));
        return;
    };
    for (key, value) in fields {
        let path = format!("{path}.{key}");
        if let Some(index) = names.iter().position(|&name| name == key) {
            apply_color(&mut targets[index], value, &path, problems);
        } else {
            problems.push(t!("config-unknown-key", key = path));
        }
    }
}

fn apply_color(target: &mut Color, value: &Json, path: &str, problems: &mut Vec<String>) {
    if let Some(color) = value.as_str().and_then(parse_color) {
        *target = color;
    } else {
        problems.push(t!("config-custom-theme-invalid-color", name = path));
    }
}

fn parse_color(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 6) || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(digits, 16).ok()?;
    if digits.len() == 6 {
        return Some(Color::hex(rgb));
    }
    let red = (rgb >> 8) * 17;
    let green = ((rgb >> 4) & 0xf) * 17;
    let blue = (rgb & 0xf) * 17;
    Some(Color::hex((red << 16) | (green << 8) | blue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{EMBER, WINC_DAY, WINC_NIGHT};

    #[test]
    fn empty_theme_uses_light_defaults() {
        let (theme, problems) = parse_theme("my-theme", "{}").unwrap();
        assert!(problems.is_empty());
        assert_eq!(theme.id, "my-theme");
        assert_eq!(theme.name, "my-theme");
        assert!(!theme.dark);
        assert_eq!(theme.palette, WINC_DAY);
    }

    #[test]
    fn dark_without_a_base_uses_dark_defaults() {
        let (theme, problems) = parse_theme("my-theme", r#"{"dark":true}"#).unwrap();
        assert!(problems.is_empty());
        assert!(theme.dark);
        assert_eq!(theme.palette, WINC_NIGHT);
    }

    #[test]
    fn ember_base_keeps_its_appearance_and_adjustment() {
        let (theme, problems) = parse_theme("my-theme", r#"{"base":"ember"}"#).unwrap();
        assert!(problems.is_empty());
        assert!(theme.dark);
        assert_eq!(theme.palette, EMBER);
    }

    #[test]
    fn each_color_override_changes_only_its_token() {
        let base = BuiltIn::by_id("sky").unwrap();
        let color = Color::hex(0x12AB34);
        for (overrides, token) in [
            (
                r##"{"syntax":{"comment":"#12ab34"}}"##,
                Tokens {
                    syntax: {
                        let mut syntax = base.tokens.syntax;
                        syntax[5] = color;
                        syntax
                    },
                    ..base.tokens
                },
            ),
            (
                r##"{"accent":"#12AB34"}"##,
                Tokens {
                    accent: color,
                    ..base.tokens
                },
            ),
            (
                r##"{"ansi":{"brightCyan":"#12aB34"}}"##,
                Tokens {
                    ansi: {
                        let mut ansi = base.tokens.ansi;
                        ansi[14] = color;
                        ansi
                    },
                    ..base.tokens
                },
            ),
            (
                r##"{"gutter":{"current":"#12Ab34"}}"##,
                Tokens {
                    gutter: [base.tokens.gutter[0], color],
                    ..base.tokens
                },
            ),
            (
                r##"{"git":{"added":"#12Ab34"}}"##,
                Tokens {
                    git: {
                        let mut git = base.tokens.git;
                        git[1] = color;
                        git
                    },
                    ..base.tokens
                },
            ),
        ] {
            let text = format!(r#"{{"base":"sky","colors":{overrides}}}"#);
            let (theme, problems) = parse_theme("my-theme", &text).unwrap();
            assert!(problems.is_empty(), "{overrides}: {problems:?}");
            assert_eq!(theme.palette, base.build(token), "{overrides}");
        }
    }

    #[test]
    fn changing_appearance_skips_the_base_adjustment() {
        let (theme, problems) = parse_theme("my-theme", r#"{"base":"sky","dark":true}"#).unwrap();
        assert!(problems.is_empty());
        assert!(theme.dark);
        let base = BuiltIn::by_id("sky").unwrap();
        let tokens = Tokens {
            dark: true,
            ..base.tokens
        };
        assert_eq!(theme.palette, Palette::build(tokens));
        assert_ne!(theme.palette, base.build(tokens));
    }

    #[test]
    fn ignored_settings_report_paths_and_leave_valid_overrides_in_place() {
        let text = r##"{
            "name": 42,
            "base": "unknown-theme",
            "dark": true,
            "tintedTab": "true",
            "extra": 1,
            "colors": {
                "extra": "#123",
                "accent": "#aBc",
                "accentFill": false,
                "gutter": [],
                "syntax": {"comment": "bad color", "extra": "#123"}
            }
        }"##;
        let (theme, problems) = parse_theme("my-theme", text).unwrap();
        let paths = [
            "name",
            "base",
            "tintedTab",
            "extra",
            "colors.extra",
            "colors.accentFill",
            "colors.gutter",
            "colors.syntax.comment",
            "colors.syntax.extra",
        ];
        assert_eq!(problems.len(), paths.len(), "{problems:?}");
        for path in paths {
            assert!(
                problems.iter().any(|problem| problem.contains(path)),
                "{path}: {problems:?}"
            );
        }
        assert_eq!(theme.name, "my-theme");
        assert!(theme.dark);
        let base = BuiltIn::by_id("winc-night").unwrap();
        assert_eq!(
            theme.palette,
            base.build(Tokens {
                accent: Color::hex(0xAABBCC),
                ..base.tokens
            })
        );
    }

    #[test]
    fn wrong_base_dark_and_colors_types_leave_defaults() {
        let (theme, problems) =
            parse_theme("my-theme", r#"{"base":42,"dark":"true","colors":[]}"#).unwrap();
        assert_eq!(problems.len(), 3, "{problems:?}");
        for path in ["base", "dark", "colors"] {
            assert!(problems.iter().any(|problem| problem.contains(path)));
        }
        assert!(!theme.dark);
        assert_eq!(theme.palette, WINC_DAY);
    }

    #[test]
    fn invalid_json_and_non_object_roots_fail() {
        assert!(parse_theme("my-theme", "{").is_err());
        assert!(parse_theme("my-theme", "[]").is_err());
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let text = r##"{
            // 显示名称
            "name": "My paper",
            "tintedTab": true,
            "colors": {"accent": "#123456",},
        }"##;
        let (theme, problems) = parse_theme("my-theme", text).unwrap();
        assert!(problems.is_empty());
        assert_eq!(theme.name, "My paper");
        let base = BuiltIn::by_id("winc-day").unwrap();
        assert_eq!(
            theme.palette,
            base.build(Tokens {
                tinted_tab: true,
                accent: Color::hex(0x123456),
                ..base.tokens
            })
        );
    }

    #[test]
    fn colors_require_three_or_six_ascii_hex_digits() {
        for text in [
            "123456",
            "#+12345",
            "#1234",
            "#12345678",
            "#éABCD",
            "#12fg56",
        ] {
            assert!(parse_color(text).is_none(), "{text}");
        }
        assert_eq!(parse_color("#AbC"), Some(Color::hex(0xAABBCC)));
        assert_eq!(parse_color("#aB12Ef"), Some(Color::hex(0xAB12EF)));
        assert_eq!(parse_color("#000").unwrap().a, 1.0);
    }
}
