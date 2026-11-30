//! 停靠面板的可见性、动画和焦点。

use super::*;

/// 终端停靠面板的展开、最大化和动画状态。
#[derive(Default)]
pub(crate) struct DockState {
    /// 面板开着。
    pub open: bool,
    /// 出现、收起、换位置的动画。
    pub motion: Option<PanelMotion>,
    /// 最大化（⌘⇧↩）：面板铺满编辑区一栏，编辑区不占地方。随现场保存。
    pub maximized: bool,
    /// 最大化、还原的过渡：面板在平常的大小和整栏之间伸缩。
    pub grow: Option<Clock>,
}

impl App {
    /// 网格放得下几列几行，以及像素尺寸（物理像素，程序查询时回答它）。
    pub(in crate::app) fn terminal_size(&self) -> Size {
        self.grid_size(self.terminal_content_card())
    }

    /// 内容范围为 `card` 的终端网格放得下几列几行，以及像素尺寸（见 [`Self::terminal_size`]）。
    pub(in crate::app) fn grid_size(&self, card: Rect) -> Size {
        let grid = grid_rect(card, self.fonts.terminal_line_height);
        let cols = (grid.w / self.metrics.terminal_cell).floor().max(2.0);
        let rows = (grid.h / self.fonts.terminal_line_height).floor().max(1.0);
        let scale = self
            .frame
            .renderer
            .as_ref()
            .map_or(1.0, cpui_render::Renderer::scale);
        Size {
            cols: cols.min(f32::from(u16::MAX)) as u16,
            rows: rows.min(f32::from(u16::MAX)) as u16,
            width: (cols * self.metrics.terminal_cell * scale) as u16,
            height: (rows * self.fonts.terminal_line_height * scale) as u16,
        }
    }

    /// 正在用的一栏的网格放不下一整行的零头（见 [`grid_slack`]）。
    pub(super) fn terminal_slack(&self) -> f32 {
        let card = self.terminal_group_card_in(self.layout.terminal);
        grid_slack(card, self.fonts.terminal_line_height)
    }

    /// 终端面板铺满编辑区一栏的程度：0 是平常的大小，1 是铺满。最大化、还原时随时钟过渡。
    pub(in crate::app) fn terminal_fill(&self) -> f32 {
        match self.terminal.primary.grow {
            Some(clock) if self.terminal.primary.maximized => clock.progress(),
            Some(clock) => 1.0 - clock.progress(),
            None if self.terminal.primary.maximized => 1.0,
            None => 0.0,
        }
    }

    /// 是否把面板放在编辑区右边（`terminal.position` 为 `"right"`）。
    pub(crate) fn terminal_right(&self) -> bool {
        self.config.terminal_right == Some(true)
    }

    fn panel_clock(&mut self, duration: Duration) -> Option<Clock> {
        #[cfg(test)]
        if let Some(at) = self.terminal.frozen {
            return Some(Clock::frozen(at, duration));
        }
        self.clock(duration)
    }

    /// 显示或收起面板，带动画。收起时焦点回到编辑区。
    ///
    /// 只改面板，不新建、不关标签。
    pub(in crate::app) fn set_terminal_open(&mut self, open: bool) {
        if open == self.terminal.primary.open {
            return;
        }
        let from = self.terminal_shown().0;
        self.terminal.primary.open = open;
        // 打开时正在看的标签就在眼前，它的未读点不需要保留。
        if open && let Some(tab) = self.terminal.tabs.get_mut(self.terminal.active) {
            tab.unseen = None;
        }
        if !open && !self.terminal_in_editor() {
            self.finish_terminal_rename(true);
        }
        if !open
            && ((!self.terminal_in_editor() && self.focus.in_terminal())
                || self.focus_in_docked_search())
        {
            self.focus = Focus::Editor;
        }
        self.terminal.primary.motion =
            self.panel_clock(SIDEBAR_ANIMATION)
                .map(|clock| PanelMotion {
                    from,
                    moved: false,
                    clock,
                });
    }

    /// 状态栏上的终端按钮、标签栏右端的收起按钮和 ⌘J：面板开着就收起，收起时就打开（没有标签时
    /// 开一个）。与焦点位置无关，收起时焦点在面板外的留在原处。
    pub(in crate::app) fn click_terminal_button(&mut self) {
        if self.terminal.primary.open {
            self.set_terminal_open(false);
        } else {
            self.open_terminal_panel();
        }
        self.reset_blink();
        self.relayout();
        self.request_redraw();
    }

    /// 面板露出的比例（0 到 1）和在哪一边（在右边为真）。
    pub(crate) fn terminal_shown(&self) -> (f32, bool) {
        let right = self.terminal_right();
        let target = if self.terminal.primary.open { 1.0 } else { 0.0 };
        let Some(motion) = self.terminal.primary.motion else {
            return (target, right);
        };
        if !motion.moved {
            return (motion.clock.between(motion.from, target), right);
        }
        let ease = |t: f32| 1.0 - (1.0 - t.min(1.0)).powi(3);
        let t = motion.clock.linear() * 2.0;
        if t < 1.0 {
            (1.0 - ease(t), !right)
        } else {
            (ease(t - 1.0), right)
        }
    }

    /// 最大化或还原面板（⌘⇧↩）。
    ///
    /// 大小逐渐变化，shell 随尺寸更新重排，与拖动分隔条时相同。面板收起时打开并直接最大化。
    /// 最大化后编辑区看不见，焦点放进面板。
    pub(in crate::app) fn toggle_terminal_maximized(&mut self) {
        if !self.terminal.primary.open {
            self.terminal.primary.maximized = true;
            self.open_terminal_panel();
        } else {
            self.terminal.primary.maximized = !self.terminal.primary.maximized;
            self.start_terminal_grow();
            if self.terminal.primary.maximized && !self.focus.in_terminal() {
                self.focus = Focus::Terminal;
            }
        }
        self.reset_blink();
        self.relayout();
        self.request_redraw();
    }

    /// 开始最大化、还原的过渡：面板在平常的大小和整栏之间伸缩，方向由 `maximized` 决定。
    ///
    /// 上一段过渡还没走完时（例如拖动时吸附又松开）从当前的位置往回走。
    pub(in crate::app) fn start_terminal_grow(&mut self) {
        self.terminal.primary.grow = match self.terminal.primary.grow.filter(|clock| !clock.done())
        {
            Some(clock) => Some(clock.reversed()),
            None => self.panel_clock(SIDEBAR_ANIMATION),
        };
    }

    /// 要在编辑区里打开或切换文件：面板最大化着时先还原，让出编辑区。
    pub(in crate::app) fn make_room_for_editor(&mut self) {
        if self.terminal.primary.open && self.terminal.primary.maximized {
            self.toggle_terminal_maximized();
        }
    }

    /// 切换面板的位置（编辑区右边或下面），写回配置文件并重新排版。
    ///
    /// 开着时先在原来的位置收起，
    /// 再从新位置出来。
    pub(in crate::app) fn toggle_terminal_position(&mut self) {
        self.config.terminal_right = Some(!self.terminal_right());
        self.save_config();
        if self.terminal.primary.open {
            self.terminal.primary.motion =
                self.panel_clock(MOVE_ANIMATION).map(|clock| PanelMotion {
                    from: 1.0,
                    moved: true,
                    clock,
                });
        }
        self.relayout();
        self.request_redraw();
    }
}
