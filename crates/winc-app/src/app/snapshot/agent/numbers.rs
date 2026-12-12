use super::*;
use crate::app::agent::{ContextUsage, ToolKind};

#[test]
fn agent_numbers_use_grouped_counts_in_transcript_and_popover() {
    let mut app = app_with(&sample_folder("agent-number-format"), false);
    app.config.agent_enabled = Some(true);
    app.run_action(Action::ToggleAgent);
    app.agent
        .chat
        .session
        .add(Role::User, "Inspect token usage");
    app.agent.chat.session.add(Role::Codex, "Done.");
    app.agent.chat.session.add(
        Role::Timing {
            elapsed: std::time::Duration::from_secs(255),
            clock: (4, 24, 33),
            tokens: Some(1_297_171),
        },
        "",
    );
    app.agent.chat.session.context_usage = Some(ContextUsage {
        used: Some(147_000),
        total: 4_914_063,
        window: Some(258_400),
        last_cache: Some((146_944, 148_128)),
        thread_cache: Some((4_713_216, 4_884_161)),
    });
    app.agent
        .chat
        .session
        .tool_usage
        .counts
        .insert(ToolKind::Terminal, 1_234);
    paint(&mut app);
    let transcript = transcript_text(&mut app);
    assert!(transcript.contains("04:24:33"));
    assert!(transcript.contains("4:15"));
    assert!(transcript.contains("1,297,171 tokens"));
    assert!(!transcript.contains("1297171"));
    let usage = app.agent.chat.session.context_usage;
    let rpc = app.agent.capture_rpc();
    let button = app
        .agent_parts()
        .unwrap()
        .controls
        .into_iter()
        .find(|(control, _)| *control == Control::Usage)
        .unwrap()
        .1;
    click(&mut app, center(button));
    assert_eq!(app.agent.chat.session.context_usage, usage);
    assert!(
        rpc.try_recv().is_err(),
        "formatting must not trigger protocol requests"
    );
    shoot_if_asked(&mut app, "agent-number-format");
    let card = app.agent_usage_popup().unwrap();
    assert_eq!(card.intersect(app.layout.agent), card);
}
