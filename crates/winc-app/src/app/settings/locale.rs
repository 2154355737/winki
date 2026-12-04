//! 界面语言变化时更新设置浮层的文案和快照。

use super::*;

impl App {
    /// 更新打开的设置浮层，丢弃含有旧语言文案的绘制快照和弹出菜单。
    pub(crate) fn settings_locale_changed(&mut self) {
        if self.settings.open {
            self.relocalize_format_rows();
            self.relocalize_lsp_rows();
            self.settings.error = self.localized_settings_error();
            self.dismiss_popup();
        } else if self.settings.motion.take().is_none() {
            return;
        }
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.request_redraw();
    }

    /// 根据当前输入或配置重新生成验证失败的提示。
    fn localized_settings_error(&self) -> Option<(Setting, String)> {
        let &(setting, _) = self.settings.error.as_ref()?;
        let draft = self
            .settings
            .editing
            .as_ref()
            .filter(|(s, _)| *s == setting);
        let text = match setting {
            Setting::EditorRulers => {
                t!(
                    "settings-editor-rulers-invalid",
                    max = *Config::RULER_RANGE.end()
                )
            }
            Setting::LspCommand(_) => {
                winc_editor::shell::validate_lsp_command(draft?.1.text().trim()).err()?
            }
            _ if setting.control() == SettingControl::Font => match draft {
                Some((_, field)) => font_error(&Some(field.text().trim().to_owned()))
                    .unwrap_or_else(|| t!("workspace-font-unusable").to_owned()),
                None => font_error(self.font_value(setting))?,
            },
            _ => return None,
        };
        Some((setting, text))
    }
}
