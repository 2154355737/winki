use std::sync::OnceLock;

use cpui_render::{Color, FillRule, Frame, Path, Rect};
use zeno::{Command, PathData};

/// `OpenAI` 的品牌图标，用于 Codex 面板和状态栏入口。
pub(crate) fn gpt(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    static COMMANDS: OnceLock<Vec<Command>> = OnceLock::new();
    let commands = COMMANDS.get_or_init(|| {
        // ReIcon Brands: https://brands.reicon.dev/p/openai/
        let svg =
            roxmltree::Document::parse(include_str!("openai.svg")).expect("embedded logo SVG");
        svg.root_element()
            .first_element_child()
            .and_then(|path| path.attribute("d"))
            .expect("embedded logo path")
            .commands()
            .collect()
    });
    let scale = size / 260.0;
    let x = |p: zeno::Point| cx + (p.x - 128.0) * scale;
    let y = |p: zeno::Point| cy + (p.y - 130.0) * scale;
    let mut path = Path::new();
    for &command in commands {
        match command {
            Command::MoveTo(p) => path.move_to(x(p), y(p)),
            Command::LineTo(p) => path.line_to(x(p), y(p)),
            Command::QuadTo(a, p) => path.quad_to(x(a), y(a), x(p), y(p)),
            Command::CurveTo(a, b, p) => path.cubic_to(x(a), y(a), x(b), y(b), x(p), y(p)),
            Command::Close => path.close(),
        };
    }
    frame.fill_path(&path, FillRule::NonZero, color, clip);
}
