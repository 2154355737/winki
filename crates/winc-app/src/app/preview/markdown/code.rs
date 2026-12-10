//! 可编辑的预览中，光标所在围栏代码块左上角的语言按钮：展开、收起的过渡，以及改写围栏上的
//! 语言标识。

use super::*;

/// 语言按钮展开、收起的过渡时长：与重排后各块滑到新位置的时长相同。
const HEAD_MOTION: std::time::Duration = crate::app::animation::MARKDOWN_MOTION;

/// 正在收起语言按钮的代码块在排版缓存中的标识：顶层块序号与展开程度的位模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ClosingKey {
    /// 所在的顶层块（`Markdown::blocks` 的序号）。
    pub(crate) block: usize,
    /// 按钮展开的程度（`f32` 的位模式）。
    pub(crate) head: u32,
}

/// 光标刚离开的代码块上正在收起的语言按钮：按钮连同为它腾出的高度一起回到 0，代码内容随之
/// 回到原位。
#[derive(Debug, Clone)]
pub(crate) struct Closing {
    /// 所在的顶层块（`Markdown::blocks` 的序号）。
    pub(crate) block: usize,
    /// 刚离开的代码块在顶层块中的字节范围。
    pub(crate) leaf: std::ops::Range<usize>,
    /// 开围栏上写的语言标识。
    pub(crate) lang: Arc<str>,
    /// 开始收起时的文档版本号：收起途中若文档被编辑，顶层块序号可能漂移，立即结束收起。
    revision: u64,
    /// 过渡的起点和时钟。
    motion: (f32, crate::app::Clock),
}

impl Closing {
    /// 本帧按钮展开的程度。
    pub(crate) fn head(&self) -> f32 {
        self.motion.0 * (1.0 - self.motion.1.progress())
    }

    /// 排版缓存中的标识。
    pub(crate) fn key(&self) -> ClosingKey {
        ClosingKey {
            block: self.block,
            head: self.head().to_bits(),
        }
    }

    /// 收起是否已经结束。
    fn done(&self) -> bool {
        self.motion.1.done()
    }
}

/// 光标所在的围栏代码块：顶层块序号、在顶层块中的字节范围、语言标识和文档版本号。
#[derive(Debug, Clone)]
struct ActiveCode {
    /// 所在的顶层块。
    block: usize,
    /// 叶子块相对顶层块起点的字节范围。
    leaf: std::ops::Range<usize>,
    /// 开围栏上写的语言标识。
    lang: Arc<str>,
    /// 文档版本号。
    revision: u64,
}

/// `a` 与 `b` 是否为同一个代码块：同一顶层块内范围重叠。同一块内打字或改语言时范围仍重叠；
/// 同一列表、引用内的不同代码块互不重叠。
fn same_code(
    block_a: usize,
    leaf_a: &std::ops::Range<usize>,
    block_b: usize,
    leaf_b: &std::ops::Range<usize>,
) -> bool {
    block_a == block_b && leaf_a.start < leaf_b.end && leaf_b.start < leaf_a.end
}

/// 光标所在代码块左上角语言按钮的展开程度，见 [`App::advance_code_head`]。
#[derive(Debug, Default, Clone)]
pub(crate) struct CodeHead {
    /// 光标所在代码块上按钮展开的程度：0 为收起，1 为完全展开。
    pub(crate) open: f32,
    /// 光标所在的围栏代码块；不在代码块中时为 `None`。
    active: Option<ActiveCode>,
    /// 展开过渡的起点和时钟；不在过渡中时为 `None`。
    motion: Option<(f32, crate::app::Clock)>,
    /// 光标刚离开的代码块上正在收起的按钮；收起结束后为 `None`。
    pub(crate) closing: Option<Closing>,
}

impl CodeHead {
    /// 是否仍在过渡中（展开或收起）。
    pub(crate) fn moving(&self) -> bool {
        self.motion.as_ref().is_some_and(|(_, clock)| !clock.done())
            || self.closing.as_ref().is_some_and(|closing| !closing.done())
    }
}

impl App {
    /// 推进语言按钮的展开、收起过渡，返回本帧光标所在代码块上按钮展开的程度（0 到 1）。
    ///
    /// 光标进入围栏代码块时按钮展开，代码内容随之下移；离开时按钮在刚离开的那个代码块上原处
    /// 收起，代码内容随之回到原位。只读当前帧的文本：上一帧的偏移不用于切当前的文档。排版
    /// 之前调用：按钮占用的高度计入本帧的排版（见 `winc_typeset::Raw::head` 与
    /// `winc_typeset::Closing`）。
    pub(crate) fn advance_code_head(&mut self, live: Option<&LiveLeaf>) -> f32 {
        let current_rev = self.editor.active().map(|d| d.revision);
        let now = live.and_then(|live| self.active_code(live));
        let head = &self.preview.markdown.code_head;
        let previous = head.active.clone();
        let open = head.open;
        let mut motion = head.motion;
        let mut closing = head.closing.clone();
        // 刚离开同一块又回来：接上收起途中的程度，收起让位给展开。
        let resume = closing.as_ref().and_then(|closing| {
            now.as_ref()
                .filter(|b| same_code(closing.block, &closing.leaf, b.block, &b.leaf))
                .map(|_| closing.head())
        });
        let same = match (&previous, &now) {
            (Some(a), Some(b)) => same_code(a.block, &a.leaf, b.block, &b.leaf),
            _ => false,
        };
        if !same {
            // 光标进入、离开或换到另一个代码块：旧块开始收起，新块开始展开。
            if let Some(a) = &previous
                && open > 0.0
                && current_rev == Some(a.revision)
                && let Some(clock) = self.markdown_clock(HEAD_MOTION)
            {
                closing = Some(Closing {
                    block: a.block,
                    leaf: a.leaf.clone(),
                    lang: Arc::clone(&a.lang),
                    revision: a.revision,
                    motion: (open, clock),
                });
            }
            motion = match (resume, now.is_some()) {
                (Some(from), _) => {
                    closing = None;
                    self.markdown_clock(HEAD_MOTION).map(|clock| (from, clock))
                }
                (None, true) => self.markdown_clock(HEAD_MOTION).map(|clock| (0.0, clock)),
                (None, false) => None,
            };
        }
        // 收起结束或文档被编辑：不再保留收起状态。
        if closing
            .as_ref()
            .is_some_and(|c| c.done() || Some(c.revision) != current_rev)
        {
            closing = None;
        }
        let target = if now.is_some() { 1.0 } else { 0.0 };
        let open = match &motion {
            Some((from, clock)) if !clock.done() => clock.between(*from, 1.0),
            // 过渡结束，或没有播放过渡（动态效果关闭）时直接到位。
            _ => {
                motion = None;
                target
            }
        };
        let head = &mut self.preview.markdown.code_head;
        head.active = now;
        head.motion = motion;
        head.closing = closing;
        head.open = open;
        open
    }

    /// 当前帧光标所在的围栏代码块；不是围栏代码块时为 `None`。
    fn active_code(&self, live: &LiveLeaf) -> Option<ActiveCode> {
        if live.prose || live.table {
            return None;
        }
        let text = self.live_leaf_text(live)?;
        let lang = winc_typeset::code_language(&text)?;
        let start = live.leaf.start.saturating_sub(live.range.start);
        let end = live
            .leaf
            .end
            .saturating_sub(live.range.start)
            .max(start + 1);
        Some(ActiveCode {
            block: live.block,
            leaf: start..end,
            lang: Arc::from(lang),
            revision: live.revision,
        })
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

    /// 叶子块 `live` 现在的原文；文档不是文本、范围不在字符边界上时为 `None`。
    fn live_leaf_text(&self, live: &LiveLeaf) -> Option<String> {
        let rope = self.editor.active()?.text().rope()?;
        let leaf = live.leaf.start..live.leaf.end.min(rope.len_bytes());
        rope.get_byte_slice(leaf).map(|slice| slice.to_string())
    }

    /// 光标所在围栏代码块的开围栏上写的语言标识（按 `winc_syntax::fence` 的规则切出）；光标不在
    /// 围栏代码块中时为 `None`，没有写语言时为空串。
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
            Some(_) => winc_typeset::code_language_at(&text).unwrap_or(info),
            // 「纯文本」：整个信息字符串都去掉，不留下分隔符。
            None => info,
        };
        let mut replacement = lang.unwrap_or_default().to_owned();
        // 信息字符串里原来只有属性（`{#id}`）：语言写在属性之前，用空格隔开，否则 `rust{#id}` 在
        // 其他渲染器里是一个语言名。
        if lang.is_some()
            && range.is_empty()
            && text[range.end..].starts_with(|c: char| !c.is_whitespace())
        {
            replacement.push(' ');
        }
        if text[range.clone()] == replacement {
            return true;
        }
        let caret = self.live_caret_source().map_or(range.start, |at| {
            at.saturating_sub(live.leaf.start).min(text.len())
        });
        let mut new = String::with_capacity(text.len() + replacement.len());
        new.push_str(&text[..range.start]);
        new.push_str(&replacement);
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
