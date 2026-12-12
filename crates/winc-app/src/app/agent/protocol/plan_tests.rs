use super::*;

fn started(plan: bool) -> (Session, Json) {
    let mut session = Session::default();
    session.initialize();
    session.initialized = true;
    if plan {
        session.toggle_plan();
    }
    let requests = session.prompt(
        Path::new("workspace"),
        "Plan this".into(),
        "Plan this".into(),
        false,
    );
    assert_eq!(at(&requests[0], "method"), Some("thread/start"));
    assert!(!session.can_choose_plan());
    let reply = Json::parse(r#"{"id":2,"result":{"thread":{"id":"t"},"model":"fixture-model","reasoningEffort":"high","sandbox":{"type":"workspaceWrite"},"approvalPolicy":"on-request"}}"#).unwrap();
    let requests = session.receive(Path::new("workspace"), &reply).0;
    assert_eq!(at(&requests[0], "method"), Some("turn/start"));
    (session, requests[0].clone())
}

#[test]
fn plan_mode_uses_builtin_instructions_and_keeps_model_effort_and_permissions() {
    let (mut session, request) = started(true);
    let params = request.get("params").unwrap();
    let mode = params.get("collaborationMode").unwrap();
    assert_eq!(at(mode, "mode"), Some("plan"));
    let settings = mode.get("settings").unwrap();
    assert_eq!(at(settings, "model"), Some("fixture-model"));
    assert_eq!(at(settings, "reasoning_effort"), Some("high"));
    assert!(matches!(
        settings.get("developer_instructions"),
        Some(Json::Null)
    ));
    assert_eq!(at(params, "approvalPolicy"), Some("on-request"));
    assert_eq!(
        at(params.get("sandboxPolicy").unwrap(), "type"),
        Some("workspaceWrite")
    );
    assert_eq!(
        at(&params.get("input").unwrap().as_array().unwrap()[0], "text"),
        Some("Plan this")
    );
    session.toggle_plan();
    assert!(session.plan_mode, "the first send locks the selected mode");
    session.receive(
        Path::new("workspace"),
        &Json::parse(r#"{"id":3,"result":{"turn":{"id":"first"}}}"#).unwrap(),
    );
    session.receive(Path::new("workspace"), &Json::parse(r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"first","status":"completed"}}}"#).unwrap());
    let next = session.prompt(
        Path::new("workspace"),
        "Refine it".into(),
        "Refine it".into(),
        false,
    );
    assert_eq!(
        at(
            next[0]
                .get("params")
                .unwrap()
                .get("collaborationMode")
                .unwrap(),
            "mode"
        ),
        Some("plan")
    );
}

#[test]
fn normal_mode_and_toggling_off_preserve_existing_requests() {
    let (_, normal) = started(false);
    assert!(
        normal
            .get("params")
            .unwrap()
            .get("collaborationMode")
            .is_none()
    );
    let mut session = Session::default();
    session.toggle_plan();
    session.toggle_plan();
    assert!(!session.plan_mode);
    assert!(session.can_choose_plan());
}

#[test]
fn cancellation_and_disconnect_never_unlock_a_submitted_chat() {
    let (mut session, _) = started(true);
    session.cancel_queued_prompt();
    session.disconnected();
    assert!(!session.can_choose_plan());
    session.toggle_plan();
    assert!(session.plan_mode);
    session.clear_conversation();
    assert!(session.can_choose_plan());
    assert!(!session.plan_mode);
}

#[test]
fn empty_resumed_chats_never_offer_mode_selection_and_restore_plan_mode() {
    for mode in ["plan", "default"] {
        let mut session = Session::default();
        let reply = Json::parse(&format!(r#"{{"thread":{{"id":"saved","cwd":"workspace","turns":[]}},"collaborationMode":{{"mode":"{mode}"}},"model":"fixture-model","sandbox":{{"type":"workspaceWrite"}},"approvalPolicy":"on-request"}}"#)).unwrap();
        session
            .resume(
                &reply,
                Path::new("workspace"),
                "saved",
                Permission::Workspace,
                SessionTitle::default(),
            )
            .unwrap();
        assert!(!session.can_choose_plan());
        assert_eq!(session.plan_mode, mode == "plan");
        session.disconnected();
        assert!(!session.can_choose_plan());
    }
}

#[test]
fn plan_without_a_model_never_falls_back_to_execution_mode() {
    let mut session = Session::default();
    session.toggle_plan();
    session.thread = Some("t".into());
    session.pending = Some(("Plan this".into(), "Plan this".into()));
    assert!(session.start_turn().is_none());
}
