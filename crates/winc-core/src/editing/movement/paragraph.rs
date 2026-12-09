//! 按段落移动：从一行出发越过若干个段落，停在段落的边界行上。
//!
//! 哪些行算正文、哪些行是边界、哪些行整体越过由调用方决定。Vim 的 `{` `}` 以空行为边界，
//! 只越过出发行所在的折叠。

/// 从第 `from` 行出发，向下（`forward` 为真）或向上越过 `count` 个段落，返回停下的行。
///
/// `last` 是最后一行的行号。每越过一个段落时先离开出发行，经过正文之后停在下一个边界行上，
/// 到达最后一行（向上时为第 0 行）仍没有边界时停在那一行。`classify(line)` 返回该行是否算作正文、
/// 是否为边界。`fold(line, first)` 返回需要整体越过的、包含该行的区域的首行与末行，越过时不在
/// 其中查找边界，`first` 表示该行是否为这一次的出发行。次数未用完就到达首尾时返回 `None`。
pub fn paragraph_line(
    last: usize,
    from: usize,
    forward: bool,
    count: usize,
    mut classify: impl FnMut(usize) -> (bool, bool),
    mut fold: impl FnMut(usize, bool) -> Option<(usize, usize)>,
) -> Option<usize> {
    let mut line = from;
    for remaining in (0..count).rev() {
        let mut seen_text = false;
        let mut first = true;
        loop {
            let (text, boundary) = classify(line);
            seen_text |= text;
            if let Some((start, end)) = fold(line, first) {
                line = if forward { end } else { start };
            } else if !first && seen_text && boundary {
                break;
            }
            first = false;
            let next = if forward {
                (line < last).then(|| line + 1)
            } else {
                line.checked_sub(1)
            };
            match next {
                Some(next) => line = next,
                None if remaining > 0 => return None,
                None => break,
            }
        }
    }
    Some(line)
}
