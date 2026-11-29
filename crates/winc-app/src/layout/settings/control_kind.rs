//! 设置项的控件种类和文本输入分类。

use super::Setting;

impl Setting {
    /// 是否为填写的文本（程序路径、接口地址、模型名、密钥）：没有可选的菜单，始终绘制为输入框。
    pub fn is_text_field(self) -> bool {
        matches!(
            self,
            Setting::GitPath | Setting::LatexPath | Setting::EditorRulers
        ) || self.is_ai_text()
            || self.is_copy_prompt_filter()
    }

    /// 是否为「复制为提示词」的过滤设置。
    pub fn is_copy_prompt_filter(self) -> bool {
        matches!(
            self,
            Self::CopyPromptIncludeExtensions
                | Self::CopyPromptExcludeExtensions
                | Self::CopyPromptIncludeFolders
                | Self::CopyPromptExcludeFolders
        )
    }

    /// 是否为调用模型的一项文本设置：接口地址、模型名或密钥。
    pub fn is_ai_text(self) -> bool {
        matches!(
            self,
            Setting::AiBaseUrl | Setting::AiModel | Setting::AiApiKey
        )
    }
}

/// 设置项右边的控件种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingControl {
    /// 字体名输入框。
    Font,
    /// 加减数值。
    Stepper,
    /// 外观（跟随系统、浅色、深色）的缩略图，在名称右边。
    Themes,
    /// 一排主题缩略图，在名称下面。
    ThemeList,
    /// 开关。
    Switch,
    /// 格式化工具、默认 shell：点击后弹出菜单的值；选择「自定义命令…」时换成比字体名输入框
    /// 更宽的输入框。
    Command,
    /// 组下方的文字按钮（「添加语言…」）。
    Action,
    /// 点击后弹出菜单的值，显示当前选择（如「语言」「排除的语言」）。
    Choice,
    /// 「快捷键」页的搜索框；不按设置行排列，整页单独布局（[`KeysLayout`]）。
    Search,
    /// 「关于」页顶部的产品信息：图标、名称和版本号，水平居中，没有左侧的名称；点击版本号复制
    /// （见 [`ProductParts`]）。
    Product,
    /// 右侧一段链接文字，后跟外链箭头；点击后在浏览器中打开。
    Link,
    /// 右侧的按钮（「检查更新」）。
    Button,
}
