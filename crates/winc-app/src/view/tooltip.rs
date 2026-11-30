//! 悬停提示：停留满 `TOOLTIP_DELAY` 后淡入，按目标放在按钮下方、旁边或从鼠标处开始。

use super::*;
use crate::app::lsp::hover::{HoverLine, TipKey, TipLayout, TipRow};
use crate::app::{CommitTarget, HistoryTarget};
use winc_lsp::Severity;

/// 绘制按钮的悬停提示。
///
/// 鼠标在按钮上停留满 `TOOLTIP_DELAY`（500 毫秒）才显示，避免鼠标扫过时闪现。提示位于按钮
/// 下方并水平居中；下方放不下时（状态栏上的按钮）改在上方；概览标尺上的提示位于标尺左侧。
pub(super) fn draw_tooltip(app: &mut App, frame: &mut Frame<'_>) {
    let mut language = None;
    if let Some(signature) = app.lsp_signature_card()
        && let Some(anchor) = language_anchor(app, signature.at)
    {
        language = Some(draw_language_tip(
            app,
            frame,
            anchor,
            signature.lines,
            signature.parameter,
            true,
        ));
    } else if let Some((at, lines)) = app.lsp_hover_card()
        && let Some(anchor) = language_anchor(app, at)
    {
        language = Some(draw_language_tip(app, frame, anchor, lines, None, false));
    }
    if let Some(card) = language {
        app.hits.lsp_card = card;
        return;
    }
    // 鼠标刚离开的提示在原处淡出。
    if let Some((button, label, place, clock)) = &app.overlays.tooltip.leaving {
        draw_tip(app, frame, (*button, label, *place), clock.fade_out());
    }
    // 停留时间不足时直接返回，不拼接提示文字，也不查找命中框。
    let rested = app
        .overlays
        .tooltip
        .since
        .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY);
    if !rested {
        return;
    }
    // 诊断的下划线或问题圆点：与跳转到诊断时相同的说明气泡，不遮挡诊断所在的一行。
    if let Hover::LspDiagnostic(index) = app.pointer.hover {
        let card = app
            .lsp_diagnostic_tip(index)
            .filter(|tip| app.editor.active().is_some_and(|doc| doc.id == tip.doc))
            .and_then(|tip| {
                let text = (
                    tip.at,
                    tip.message,
                    Some(tip.severity.unwrap_or(Severity::Warning)),
                );
                editor::hint::draw_hint_card(app, frame, text, (app.tooltip_opacity(), 0.0))
            });
        app.hits.lsp_card = card;
        return;
    }
    // 提交历史中的提交：画详情卡片，不画一行提示。
    if let Hover::Commit(CommitTarget::History(HistoryTarget::Commit(i))) = app.pointer.hover {
        git::commit::draw_history_card(app, frame, i, app.tooltip_opacity());
        return;
    }
    let tip = workspace::panel::tooltip(app)
        .or_else(|| workspace::search_dialog::tooltip(app))
        .or_else(|| git_tip(app));
    let (button, label): (Rect, String) = match tip {
        Some(tip) => tip,
        None => match app.pointer.hover {
            Hover::Search(button) => (
                SearchParts::new(app.layout.search).rect(button),
                button.label(),
            ),
            Hover::TreeTool(tool) => match app.hits.tree_tools.iter().find(|(_, t)| *t == tool) {
                Some(&(button, _)) => (button, tool.label().to_owned()),
                None => return,
            },
            Hover::TreeMore => match app.hits.tree_more {
                Some(button) => (button, t!("workspace-tip-more-actions").to_owned()),
                None => return,
            },
            Hover::SidebarButton => (
                app.layout.sidebar_button,
                crate::layout::with_key(t!("cmd-toggle-sidebar"), Some(Action::ToggleSidebar)),
            ),
            Hover::Browser => (app.layout.browser, t!("preview-browser-open").to_owned()),
            Hover::RunFile => (
                app.layout.run_file,
                crate::layout::with_key(t!("cmd-run-current-file"), Some(Action::RunCurrentFile)),
            ),
            Hover::Commit(crate::app::CommitTarget::Generate) => {
                match app.commit_parts().generate {
                    Some(button) => (
                        button,
                        match app.git.commit.generating.running() {
                            true => t!("git-generate-stop"),
                            false => t!("git-generate"),
                        }
                        .to_owned(),
                    ),
                    None => return,
                }
            }
            Hover::HttpRun(line) => match app.hits.http_runs.iter().find(|(_, l)| *l == line) {
                Some(&(button, _)) => (
                    button,
                    crate::layout::with_key(
                        match app.http_sending(line) {
                            true => t!("editor-http-cancel"),
                            false => t!("cmd-send-http-request"),
                        },
                        Some(Action::SendHttpRequest),
                    ),
                ),
                None => return,
            },
            Hover::Preview(mode) => {
                use winc_editor::PreviewMode::*;
                let [source, split, preview] = crate::layout::preview_segments(app.layout.preview);
                // 「预览」对应 ⇧⌘V（在源代码与预览之间切换）。
                match mode {
                    Source => (source, t!("preview-mode-source").to_owned()),
                    Split => (split, t!("preview-mode-split").to_owned()),
                    Preview => (
                        preview,
                        crate::layout::with_key(
                            t!("preview-mode-preview"),
                            Some(Action::TogglePreview),
                        ),
                    ),
                }
            }
            // 格式工具栏的按钮：名字和快捷键。
            Hover::SelectionTool(tool) => {
                let Some(&(rect, _)) = app.hits.selection_tools.iter().find(|(_, t)| *t == tool)
                else {
                    return;
                };
                (
                    rect,
                    crate::layout::with_key(tool.label(), Some(tool.action())),
                )
            }
            // Markdown 预览中的链接：提示地址，脚注的编号提示脚注的内容；可编辑的预览中另起一行
            // 说明怎样打开。
            Hover::MarkdownLink(i) | Hover::MarkdownLinkText(i)
                if !app.markdown_link_is_control(i) =>
            {
                let Some((rect, url)) = app.hits.markdown_links.get(i) else {
                    return;
                };
                let note = (url.strip_prefix("#fn-"))
                    .and_then(|n| app.preview.markdown.parsed.as_ref()?.footnote_text(n));
                let text = match note {
                    Some(note) => note,
                    None if url.starts_with("#fnref-") => return,
                    None => url.clone(),
                };
                // 无法打开的链接另起一行显示原因。
                let text = match app.preview.markdown.links.get(url) {
                    Some(broken) => format!("{text}\n{}", broken.reason()),
                    None => text,
                };
                let key = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                };
                match app.pointer.hover {
                    Hover::MarkdownLinkText(_) => {
                        let hint = t!("preview-markdown-link-hint", key = key);
                        (*rect, format!("{text}\n{hint}"))
                    }
                    _ => (*rect, text),
                }
            }
            // 日志列表中的作者头像：提示作者名和邮箱。
            Hover::Log(crate::app::git::log::LogTarget::Avatar(i)) => {
                let hit = app
                    .hits
                    .log
                    .iter()
                    .find(|(_, t)| *t == crate::app::git::log::LogTarget::Avatar(i));
                let commit = app.log_view().and_then(|v| v.commits.get(i));
                match (hit, commit) {
                    (Some(&(rect, _)), Some(c)) => (rect, format!("{} <{}>", c.author, c.email)),
                    _ => return,
                }
            }
            // 提交图中线段的目标：点击后跳转到的提交。
            Hover::Log(crate::app::git::log::LogTarget::Line(row, line)) => {
                let target = crate::app::git::log::LogTarget::Line(row, line);
                if !app.hits.log.iter().any(|(_, t)| *t == target) {
                    return;
                }
                // 线段的命中框很小，提示放在鼠标下方，不按命中框居中。
                let (mx, my) = app.mouse();
                let rect = Rect::new(mx, my + 6.0, 0.0, 0.0);
                let commit = app
                    .log_line_target(row, line)
                    .and_then(|j| app.log_view().and_then(|v| v.commits.get(j)));
                let label = match commit {
                    Some(c) => t!(
                        "workspace-tip-log-go-to",
                        commit = crate::app::git::log::short(&c.oid),
                        subject = c.subject.as_str()
                    ),
                    None => t!("workspace-tip-log-target-not-loaded").to_owned(),
                };
                (rect, label)
            }
            // 日志分支面板中截短了的分支、标签和目录名：提示全名。
            Hover::Log(crate::app::git::log::LogTarget::BranchRow(i))
                if app.git.log.long_branches.contains(&i) =>
            {
                use crate::app::git::log::{BranchRow, LogTarget};
                let hit = app
                    .hits
                    .log
                    .iter()
                    .find(|(_, t)| *t == LogTarget::BranchRow(i));
                let row = app.log_branch_rows().into_iter().nth(i);
                let name = match row {
                    Some(BranchRow::Branch { index, .. }) => {
                        app.git.branches.get(index).map(|b| b.name.clone())
                    }
                    Some(BranchRow::Tag(index)) => app.git.tags.get(index).cloned(),
                    Some(BranchRow::Folder { path, .. }) => Some(path),
                    _ => None,
                };
                match (hit, name) {
                    (Some(&(rect, _)), Some(name)) => (rect, name),
                    _ => return,
                }
            }
            // 日志详情中目录被截短或文件被改名的条目：显示完整路径。
            Hover::Log(crate::app::git::log::LogTarget::File(i))
                if app.git.log.long_files.contains(&i) =>
            {
                let hit = app
                    .hits
                    .log
                    .iter()
                    .find(|(_, t)| *t == crate::app::git::log::LogTarget::File(i));
                match (hit, app.log_file_tip(i)) {
                    (Some(&(rect, _)), Some(tip)) => (rect, tip),
                    _ => return,
                }
            }
            // 日志列表中延伸到右端仍放不下的提交说明：提示整句。
            Hover::Log(crate::app::git::log::LogTarget::Row(i))
                if app.git.log.clipped == Some(i) =>
            {
                let hit = app
                    .hits
                    .log
                    .iter()
                    .find(|(_, t)| *t == crate::app::git::log::LogTarget::Row(i));
                let commit = app.log_view().and_then(|v| v.commits.get(i));
                match (hit, commit) {
                    (Some(&(rect, _)), Some(c)) => (rect, c.subject.clone()),
                    _ => return,
                }
            }
            _ => return,
        },
    };
    use crate::app::animation::TipPlace;
    use crate::app::git::log::LogTarget;
    let place = match app.pointer.hover {
        Hover::RulerChange(_) => TipPlace::Beside,
        // 列表的一行：提示从开始悬停时鼠标的位置开始。
        Hover::Log(LogTarget::Row(_) | LogTarget::BranchRow(_) | LogTarget::File(_)) => {
            TipPlace::Pointer
        }
        _ => TipPlace::Below,
    };
    let button = match place {
        TipPlace::Pointer => Rect::new(app.overlays.tooltip.pointer_x, button.y, 0.0, button.h),
        _ => button,
    };
    let tip = (button, label.as_str(), place);
    draw_tip(app, frame, tip, app.tooltip_opacity());
    *app.overlays.tooltip.last.borrow_mut() = Some((button, label, place));
}

/// 返回 Git 面板标题行的按钮、日志标签栏右端的「移至面板」、提交历史标题行按钮的提示：对着的
/// 范围和文字；鼠标不在这些位置上时为 `None`。
fn git_tip(app: &App) -> Option<(Rect, String)> {
    use crate::app::git::panel::PanelHit;
    let commit_hit = |target| {
        app.hits
            .commit
            .iter()
            .find(|(_, t)| *t == target)
            .map(|h| h.0)
    };
    match app.pointer.hover {
        Hover::GitPanel(hit) => {
            let rect = match hit {
                PanelHit::ToPanel => app.layout.terminal_return,
                _ => app.hits.git_panel.iter().find(|(_, h)| *h == hit)?.0,
            };
            let label = match hit {
                PanelHit::ToEditor => t!("git-panel-move-to-editor").to_owned(),
                PanelHit::ToPanel => t!("git-panel-move-to-panel").to_owned(),
                PanelHit::Maximize if app.git.panel.full => t!("terminal-restore-panel").to_owned(),
                PanelHit::Maximize => t!("terminal-maximize-panel").to_owned(),
                PanelHit::Hide => {
                    crate::layout::with_key(t!("git-panel-hide"), Some(Action::GitShowLog))
                }
                _ => return None,
            };
            Some((rect, label))
        }
        Hover::Commit(target @ CommitTarget::History(HistoryTarget::Log)) => {
            let tip = t!("menu-log-show-in-log");
            let label = crate::layout::with_key(tip, Some(Action::GitShowLog));
            Some((commit_hit(target)?, label))
        }
        _ => None,
    }
}

/// 画一条提示：对着 `button`，文字 `label`，位置见 [`crate::app::animation::TipPlace`]。整条
/// 按 `opacity` 变淡，用于淡入淡出。
fn draw_tip(
    app: &App,
    frame: &mut Frame<'_>,
    tip: (Rect, &str, crate::app::animation::TipPlace),
    opacity: f32,
) {
    let (button, label, place) = tip;
    frame.with_opacity(opacity, |frame| {
        draw_tip_card(app, frame, button, label, place)
    });
}

/// 绘制一张常规悬停提示。
fn draw_tip_card(
    app: &App,
    frame: &mut Frame<'_>,
    button: Rect,
    label: &str,
    place: crate::app::animation::TipPlace,
) {
    let p = &*app.palette;
    // 提示分「名称   快捷键」两栏，快捷键以淡色显示在右侧，两栏间距至少 16 逻辑像素。含 `\n` 时
    // 第一段为正文，其余各段为淡色说明（如标签的文件名和所在目录）。
    let (name, key) = match label.split_once(crate::layout::TIP_KEY) {
        Some((name, key)) => (name, Some(key)),
        None => (label, None),
    };
    let size = app.fonts.ui_small;
    let key_w = key.map_or(0.0, |k| 16.0 + frame.measure(Font::ui(size), k));
    // 提示宽度不超过 `TOOLTIP_MAX_WIDTH`，也不超出窗口（左右各留 4 逻辑像素边距）；
    // 文字区再减去左右各 10 逻辑像素的内边距。
    let max_width = TOOLTIP_MAX_WIDTH.min(app.layout.window.w - 8.0);
    let room = max_width - 20.0;
    let lines = tip_lines(name, room, key_w, |piece| {
        frame.measure(Font::ui(size), piece)
    });
    let name_w = lines
        .iter()
        .map(|(line, _)| frame.measure(Font::ui(size), line))
        .fold(0.0, f32::max);
    let width = (name_w + key_w + 20.0).min(max_width);
    // 单行高 26 逻辑像素，每多一行增加 18。
    let height = 8.0 + TIP_LINE * lines.len() as f32;
    let rect = tip_rect(
        app,
        button,
        place,
        (false, app.layout.window),
        width,
        height,
    );
    draw_card(frame, p, rect, RADIUS_ROW, p.popup_bg);
    for (i, &(line, body)) in lines.iter().enumerate() {
        let row = tip_row(rect, i);
        let color = if body { p.text } else { p.text_dim };
        ui_text_small(frame, app, rect.x + 10.0, row, line, color, rect);
    }
    if let Some(key) = key {
        let w = frame.measure(Font::ui(size), key);
        ui_text_small(
            frame,
            app,
            rect.right() - 10.0 - w,
            tip_row(rect, 0),
            key,
            p.text_dim,
            rect,
        );
    }
}

/// 悬停提示的行高（逻辑像素，18）。
///
/// 容纳小号界面字体和等宽说明文字，同时让多行说明保持紧凑。
const TIP_LINE: f32 = 18.0;

/// 悬停提示中分隔线所占高度（逻辑像素，9）。
///
/// 在水平分隔线上下各留出均等空隙，区分代码块与正文说明。
const TIP_RULE: f32 = 9.0;

/// 返回一张提示卡中指定行的文字区域。
fn tip_row(card: Rect, line: usize) -> Rect {
    Rect::new(
        card.x,
        card.y + 4.0 + TIP_LINE * line as f32,
        card.w,
        TIP_LINE,
    )
}

/// 按目标和可用区域定位悬停或签名卡片。
///
/// `above` 为真时优先放在目标上方。卡片在 `bounds` 内的一侧放不下时改放另一侧，两侧都放不下时
/// 放在空间较大的一侧。水平方向只限制在窗口内。
fn tip_rect(
    app: &App,
    button: Rect,
    place: crate::app::animation::TipPlace,
    (above, bounds): (bool, Rect),
    width: f32,
    height: f32,
) -> Rect {
    use crate::app::animation::TipPlace;

    if place == TipPlace::Beside {
        // 概览标尺紧靠窗口右边缘：提示放在标尺左侧、与鼠标同高，不遮挡鼠标所指的标记。
        Rect::new(
            button.x - 8.0 - width,
            button.y + button.h / 2.0 - height / 2.0,
            width,
            height,
        )
    } else {
        let (up, down) = (button.y - 6.0 - height, button.bottom() + 6.0);
        let fits_up = up >= bounds.y;
        let fits_down = down + height <= bounds.bottom();
        let y = match (above, fits_up, fits_down) {
            (true, true, _) | (false, true, false) => up,
            (_, _, true) => down,
            _ if button.y - bounds.y > bounds.bottom() - button.bottom() => up,
            _ => down,
        };
        // 对着一行时文字从鼠标处开始，对着按钮时居中。
        let x = match place {
            TipPlace::Pointer => button.x - 10.0,
            _ => button.x + (button.w - width) / 2.0,
        };
        let right = (app.layout.window.right() - width - 4.0).max(4.0);
        Rect::new(x.clamp(4.0, right), y, width, height)
    }
}

/// 返回编辑区内语言提示所附的字符区域。
fn language_anchor(app: &App, at: usize) -> Option<Rect> {
    let (x, y) = app.anchor_point(at)?;
    if !app.layout.text.contains(x, y + app.fonts.line_height / 2.0) {
        return None;
    }
    Some(Rect::new(x, y, app.metrics.cell, app.fonts.line_height))
}

/// 根据代码块围栏语言或当前文档语言解析词法高亮规则。
fn resolve_code_language(
    lang: Option<&str>,
    fallback: Option<&'static winc_syntax::Language>,
) -> Option<&'static winc_syntax::Language> {
    if let Some(name) = lang.filter(|name| !name.is_empty()) {
        if let Some(found) = winc_syntax::find(name) {
            return Some(found);
        }
        let by_ext = winc_syntax::detect(&format!("x.{name}"));
        if by_ext.compiled.is_some() {
            return Some(by_ext);
        }
    }
    fallback.filter(|lang| lang.compiled.is_some())
}

/// 按词法标记使用等宽字体绘制一段代码，返回绘制结束时的横坐标。
fn draw_code_tokens(
    frame: &mut Frame<'_>,
    p: &Palette,
    size: f32,
    (mut x, y): (f32, f32),
    (text, tokens, offset): (&str, &[winc_syntax::Token], usize),
    clip: Rect,
) -> f32 {
    if tokens.is_empty() {
        return frame.text(Font::mono(size), (x, y), text, p.text, clip);
    }
    let mut token = tokens.partition_point(|item| item.end <= offset);
    let mut run_start = 0;
    let mut run_kind: Option<winc_syntax::TokenKind> = None;
    for (col, (byte, _)) in text.char_indices().enumerate() {
        let at = offset + col;
        while tokens.get(token).is_some_and(|item| item.end <= at) {
            token += 1;
        }
        let kind = tokens
            .get(token)
            .filter(|item| item.start <= at)
            .map_or(winc_syntax::TokenKind::Text, |item| item.kind);
        if let Some(current) = run_kind
            && current != kind
        {
            x = frame.text(
                editor::token_font(current, size),
                (x, y),
                &text[run_start..byte],
                p.token(current),
                clip,
            );
            run_start = byte;
        }
        run_kind = Some(kind);
    }
    if let Some(kind) = run_kind {
        x = frame.text(
            editor::token_font(kind, size),
            (x, y),
            &text[run_start..],
            p.token(kind),
            clip,
        );
    }
    x
}

/// 沿用悬停提示的卡片和折行规则，代码块使用等宽字体与词法着色，分隔线绘制为细横线。
///
/// 卡片限制在编辑区的文字区域内，不遮挡标签栏；返回绘制的卡片，没有可绘制的内容时为 `None`。
/// 折行、着色和测量的结果缓存在 [`TipLayout`] 中，说明内容与排版条件不变时只绘制。
fn draw_language_tip(
    app: &App,
    frame: &mut Frame<'_>,
    anchor: Rect,
    lines: &[HoverLine],
    emphasis: Option<std::ops::Range<usize>>,
    above: bool,
) -> Option<Rect> {
    use crate::app::animation::TipPlace;

    let size = app.fonts.ui_small;
    let area = app.layout.text;
    let max_width = TOOLTIP_MAX_WIDTH.min(app.layout.window.w - 8.0);
    // 高度不超过文字区域的一半，锚点在任何一行时都至少有一侧放得下。
    let max_h = (area.h / 2.0 - 8.0).max(TIP_LINE);
    let fallback = app.editor.active().map(|doc| doc.highlighter.language());
    let (ui, mono) = (app.metrics.ui, app.metrics.mono);
    let key = TipKey {
        size,
        bounds: (max_width, max_h),
        fonts: [ui.ascent, ui.cell, mono.ascent, mono.cell],
        above,
        emphasis: emphasis.is_some(),
        fallback: fallback.map(|language| language.id),
    };
    let mut layout = app.lsp_tip_layout().borrow_mut();
    if !layout.matches(lines, &key) {
        layout_language_tip(frame, &mut layout, lines, key, fallback);
    }
    if layout.rows.is_empty() {
        return None;
    }
    let width = (layout.width + 20.0).min(max_width);
    let height = 8.0 + layout.height;
    let card = tip_rect(app, anchor, TipPlace::Pointer, (above, area), width, height);
    let p = &*app.palette;
    draw_card(frame, p, card, RADIUS_ROW, p.popup_bg);
    let mut top = card.y + 4.0;
    for (i, item) in layout.rows.iter().enumerate() {
        let row = Rect::new(card.x, top, card.w, TIP_LINE);
        let (x, y) = (card.x + 10.0, ui_baseline(app, row, size));
        match item {
            TipRow::Rule => {
                let line_y = (top + TIP_RULE / 2.0).floor();
                frame.rect_clipped(
                    Rect::new(card.x + 10.0, line_y, (card.w - 20.0).max(0.0), 1.0),
                    0.0,
                    p.separator,
                    card,
                );
                top += TIP_RULE;
                continue;
            }
            TipRow::Code {
                line,
                bytes,
                offset,
            } => {
                let text = &layout.lines[*line].text[bytes.clone()];
                if i == 0
                    && let Some(range) = emphasis.clone()
                    && let (Some(before), Some(active), Some(after)) = (
                        text.get(..range.start),
                        text.get(range.clone()),
                        text.get(range.end..),
                    )
                {
                    let font = Font::mono(size);
                    let start = frame.text(font, (x, y), before, p.text, card);
                    let end = frame.text(font, (start, y), active, p.accent, card);
                    frame.text(font, (end, y), after, p.text, card);
                } else {
                    let tokens = &layout.tokens[*line];
                    draw_code_tokens(frame, p, size, (x, y), (text, tokens, *offset), card);
                }
            }
            TipRow::Text { line, bytes } => {
                let text = &layout.lines[*line].text[bytes.clone()];
                let color = if i == 0 || !above { p.text } else { p.text_dim };
                frame.text(Font::ui(size), (x, y), text, color, card);
            }
        }
        top += TIP_LINE;
    }
    Some(card)
}

/// 按 `key` 中的宽度折行并为代码块着色，结果写入 `layout`。超出最大高度的行不排入。
fn layout_language_tip(
    frame: &mut Frame<'_>,
    layout: &mut TipLayout,
    lines: &[HoverLine],
    key: TipKey,
    fallback: Option<&'static winc_syntax::Language>,
) {
    use crate::app::lsp::hover::HoverKind;

    let TipKey {
        size,
        bounds: (max_width, max_h),
        above,
        emphasis,
        ..
    } = key;
    let room = (max_width - 20.0).max(1.0);
    layout.key = Some(key);
    layout.lines.clear();
    layout.lines.extend_from_slice(lines);
    layout.rows.clear();
    layout.tokens.clear();
    layout.tokens.resize_with(lines.len(), Vec::new);
    let (rows, tokens) = (&mut layout.rows, &mut layout.tokens);
    let (mut width, mut height) = (0.0_f32, 0.0_f32);
    let mut code_state = winc_syntax::LineState::Normal;
    for (index, line) in lines.iter().enumerate() {
        let (font, code) = match &line.kind {
            HoverKind::Rule => {
                if height + TIP_RULE > max_h {
                    break;
                }
                rows.push(TipRow::Rule);
                height += TIP_RULE;
                continue;
            }
            HoverKind::Text => (Font::ui(size), false),
            HoverKind::Code { lang, first } => {
                let language = resolve_code_language(lang.as_deref(), fallback);
                if *first {
                    code_state =
                        language.map_or(winc_syntax::LineState::Normal, |l| l.start_state());
                }
                if let Some(language) = language
                    && !(above && rows.is_empty() && emphasis)
                {
                    let out = &mut tokens[index];
                    code_state = winc_syntax::highlight_text(language, &line.text, code_state, out);
                }
                (Font::mono(size), true)
            }
        };
        // 签名帮助的首行不折行，活动参数的字节范围以整行为准。
        let wrap = if code && above && rows.is_empty() {
            vec![line.text.as_str()]
        } else {
            crate::layout::wrap_text(&line.text, room, |text| frame.measure(font, text))
        };
        for text in wrap {
            if height + TIP_LINE > max_h && !rows.is_empty() {
                break;
            }
            width = width.max(frame.measure(font, text));
            let start = text.as_ptr() as usize - line.text.as_ptr() as usize;
            let bytes = start..start + text.len();
            rows.push(if code {
                let offset = line.text[..start].chars().count();
                TipRow::Code {
                    line: index,
                    bytes,
                    offset,
                }
            } else {
                TipRow::Text { line: index, bytes }
            });
            height += TIP_LINE;
        }
        if height + TIP_LINE > max_h {
            break;
        }
    }
    while matches!(rows.last(), Some(TipRow::Rule)) {
        rows.pop();
        height -= TIP_RULE;
    }
    (layout.width, layout.height) = (width, height);
}

/// 把提示正文 `name` 按宽度 `room`（逻辑像素）折行，返回各行及其是否属于正文段。
///
/// `name` 以 `\n` 分段，第一段为正文，其余为说明；正文折出的各行都属于正文段。快捷键只占
/// 第一行，因此第一段的宽度再减去 `key_w`。`measure` 返回一段文字的宽度（逻辑像素）。
pub(super) fn tip_lines(
    name: &str,
    room: f32,
    key_w: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<(&str, bool)> {
    let mut lines = Vec::new();
    for (i, part) in name.split('\n').enumerate() {
        let width = (room - if i == 0 { key_w } else { 0.0 }).max(1.0);
        let wrapped = crate::layout::wrap_text(part, width, &mut measure);
        lines.extend(wrapped.into_iter().map(|line| (line, i == 0)));
    }
    lines
}
