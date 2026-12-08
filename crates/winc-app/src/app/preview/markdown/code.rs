//! 可编辑的预览中，光标所在围栏代码块左上角的语言按钮：展开的过渡，以及改写围栏上的语言标识。

use super::*;

/// 语言按钮展开的过渡时长：与重排后各块滑到新位置的时长相同。
const HEAD_MOTION: std::time::Duration = crate::app::animation::MARKDOWN_MOTION;

/// 光标所在代码块左上角语言按钮的展开程度，见 [`App::code_head`]。
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct CodeHead {
    /// 当前展开的程度：0 为收起，1 为完全展开。
    pub(crate) height: f32,
    /// 光标是否在围栏代码块中（按钮的目标状态）。
    shown: bool,
    /// 过渡的起点和时钟；不在过渡中时为 `None`。
    motion: Option<(f32, crate::app::Clock)>,
}

impl CodeHead {
    /// 是否仍在过渡中。
    pub(crate) fn moving(&self) -> bool {
        self.motion.as_ref().is_some_and(|(_, clock)| !clock.done())
    }
}

impl App {
    /// 推进光标所在代码块左上角语言按钮的展开过渡，返回本帧按钮展开的程度（0 到 1）。
    ///
    /// 光标进入围栏代码块时按钮展开，代码内容随之下移；离开时按钮随原文一起淡出，不再过渡。
    /// 排版之前调用：按钮占用的高度计入本帧的排版（见 `winc_typeset::Raw::head`）。
    pub(crate) fn code_head(&mut self, live: Option<&LiveLeaf>) -> f32 {
        let wanted = live.is_some_and(|live| self.live_code_block(live));
        let target = f32::from(wanted);
        let started = wanted != self.preview.markdown.code_head.shown;
        let clock = match (started, wanted) {
            (true, true) => self.head_clock(),
            _ => None,
        };
        let head = &mut self.preview.markdown.code_head;
        if started {
            head.shown = wanted;
            head.motion = clock.map(|clock| (head.height, clock));
        }
        match &head.motion {
            Some((from, clock)) if !clock.done() => head.height = clock.between(*from, target),
            // 过渡结束，或没有播放过渡（动态效果关闭、光标离开）时直接到位。
            _ => {
                head.motion = None;
                head.height = target;
            }
        }
        head.height
    }

    /// 返回语言按钮展开过渡的时钟；没有窗口、动态效果关闭时为 `None`。
    fn head_clock(&mut self) -> Option<crate::app::Clock> {
        #[cfg(test)]
        if let Some(at) = self.preview.markdown.frozen {
            return Some(crate::app::Clock::frozen(at, HEAD_MOTION));
        }
        self.clock(HEAD_MOTION)
    }

    /// 光标所在的叶子块 `live` 是否为围栏代码块（三个以上的反引号或波浪号）；与排版时判断代码框
    /// 的规则相同（见 `winc_typeset::code_language`）。
    fn live_code_block(&self, live: &LiveLeaf) -> bool {
        !live.prose
            && !live.table
            && self
                .live_leaf_text(live)
                .is_some_and(|text| winc_typeset::code_language(&text).is_some())
    }

    /// 叶子块 `live` 现在的原文；文档不是文本时为 `None`。
    fn live_leaf_text(&self, live: &LiveLeaf) -> Option<String> {
        let rope = self.editor.active()?.text().rope()?;
        let leaf = live.leaf.start..live.leaf.end.min(rope.len_bytes());
        (leaf.start <= leaf.end).then(|| rope.byte_slice(leaf).to_string())
    }

    /// 光标所在围栏代码块的开围栏上写的语言标识（信息字符串里的第一个词）；光标不在围栏代码块
    /// 中时为 `None`，没有写语言时为空串。
    pub(crate) fn live_code_info(&self) -> Option<String> {
        let live = self.live_leaf()?;
        if !self.live_code_block(&live) {
            return None;
        }
        let text = self.live_leaf_text(&live)?;
        winc_typeset::code_language(&text).map(str::to_owned)
    }

    /// 把光标所在围栏代码块的语言标识改为 `lang`（`None` 为纯文本）；光标不在围栏代码块中时返回
    /// `false`。
    ///
    /// 选中语言时只改写开围栏那一行信息字符串里的语言标识本身，其后的属性（如 `,ignore`、
    /// `{.numberLines}`）和代码内容都不变；选中「纯文本」时清空整个信息字符串——只删标识符会
    /// 留下分隔符（`,ignore` 会被认成 `Ignore` 语言）。光标留在原来的位置（位于改写范围之后时
    /// 随之平移），一次撤销即可恢复。
    pub(crate) fn live_code_language(&mut self, lang: Option<&str>) -> bool {
        let Some(live) = self.live_leaf().filter(|live| !live.prose && !live.table) else {
            return false;
        };
        let Some(text) = self.live_leaf_text(&live) else {
            return false;
        };
        let Some(info) = winc_typeset::code_info_at(&text) else {
            return false;
        };
        let range = match lang {
            // 只改写语言标识本身：其后的属性（如 `,ignore`、`{.numberLines}`）保持不变。
            Some(_) => {
                let Some(word) = winc_typeset::code_language_at(&text) else {
                    return false;
                };
                fence_token(&text, word)
            }
            // 「纯文本」：整个信息字符串都去掉，不留下分隔符。
            None => info,
        };
        let replacement = lang.unwrap_or_default();
        if &text[range.clone()] == replacement {
            return true;
        }
        let caret = self.live_caret_source().map_or(range.start, |at| {
            at.saturating_sub(live.leaf.start).min(text.len())
        });
        let mut new = String::with_capacity(text.len() + replacement.len());
        new.push_str(&text[..range.start]);
        new.push_str(replacement);
        new.push_str(&text[range.end..]);
        // 光标在改写范围之前时不动，之后时按改写的字数平移，位于其中时移到改写后的末尾。
        let caret = if caret <= range.start {
            caret
        } else if caret >= range.end {
            (caret as isize + replacement.len() as isize - (range.end - range.start) as isize)
                .max(0) as usize
        } else {
            range.start + replacement.len()
        };
        self.replace_live_text(live.leaf.start, &text, &new, caret)
    }
}

/// 围栏信息字符串里第一个词 `word`（按空白切出）中语言标识的范围：与 `winc_syntax::fence` 的切词
/// 规则一致，以空白、`,`、`{`、`}` 分隔，前导的点（`{.python}` 的写法）属于属性、不计入；整个
/// 词都是分隔符时返回 `word` 起点处的空范围。
fn fence_token(text: &str, word: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let delimiter = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}');
    let token = &text[word.clone()];
    let Some(start) = token.find(|c: char| !delimiter(c)) else {
        return word.start..word.start;
    };
    let rest = &token[start..];
    let dots = rest.len() - rest.trim_start_matches('.').len();
    let rest = &rest[dots..];
    let end = rest.find(delimiter).unwrap_or(rest.len());
    let at = word.start + start + dots;
    at..at + end
}
