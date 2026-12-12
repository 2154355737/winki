//! Per-chat FIFO. Keep entries until the server acknowledges them; never retry
//! automatically after an error, stop or disconnect (delivery may be ambiguous).

use super::*;

pub(super) const TURN_STEER: u32 = 13; // 8..=12 belong to the title-generation RPCs.
const MAX_QUEUED: usize = 32;

pub(crate) struct QueuedPrompt {
    pub(crate) key: u64,
    pub(crate) text: String,
    prompt: String,
}

impl Session {
    pub(in crate::app::agent) fn enqueue(&mut self, text: String, prompt: String) -> bool {
        let protect_pending = self.waiting() && self.queue_flight.is_none();
        if self.queue.len() + 1 + usize::from(protect_pending) > MAX_QUEUED {
            return false;
        }
        // Once type-ahead clears the composer, it can no longer hold the first
        // unacknowledged prompt for recovery. Track it as an in-flight entry.
        if protect_pending {
            let (text, prompt) = self.pending.as_ref().expect("waiting prompt").clone();
            self.queue_seq += 1;
            self.queue.push_front(QueuedPrompt {
                key: self.queue_seq,
                text,
                prompt,
            });
            self.queue_flight = Some((self.queue_seq, false));
        }
        self.queue_seq += 1;
        self.queue.push_back(QueuedPrompt {
            key: self.queue_seq,
            text,
            prompt,
        });
        true
    }

    pub(crate) fn queued_in_flight(&self, key: u64) -> bool {
        self.queue_flight.is_some_and(|(id, _)| id == key)
    }

    pub(crate) fn can_steer(&self, key: u64) -> bool {
        self.queue.iter().any(|entry| entry.key == key)
            && self.queue_flight.is_none()
            && !self.waiting()
            && !self.stopping
            && !self.compacting
    }

    pub(in crate::app::agent) fn remove_queued(&mut self, key: u64) {
        if !self.queued_in_flight(key) {
            self.queue.retain(|entry| entry.key != key);
        }
    }

    pub(in crate::app::agent) fn pause_queue(&mut self) {
        self.queue_paused = true;
        self.queue_flight = None;
        self.queue_steer_turn = None;
    }

    pub(in crate::app::agent) fn inherit_queue(&mut self, previous: &mut Self) {
        self.queue = std::mem::take(&mut previous.queue);
        self.queue_seq = previous.queue_seq;
        self.queue_paused = true;
    }

    pub(in crate::app::agent) fn advance_queue(&mut self, root: &Path) -> Option<Json> {
        if self.queue_paused || self.busy() || self.queue_flight.is_some() || !self.initialized {
            return None;
        }
        self.start_queued(root, self.queue.front()?.key)
    }

    fn start_queued(&mut self, root: &Path, key: u64) -> Option<Json> {
        let entry = self.queue.iter().find(|entry| entry.key == key)?;
        let (text, prompt) = (entry.text.clone(), entry.prompt.clone());
        self.queue_flight = Some((key, false));
        self.queue_paused = false;
        self.prompt(root, text, prompt, false).into_iter().next()
    }

    pub(in crate::app::agent) fn steer_queued(&mut self, root: &Path, key: u64) -> Option<Json> {
        if !self.can_steer(key) {
            return None;
        }
        if !self.busy() {
            return self.start_queued(root, key);
        }
        let entry = self.queue.iter().find(|entry| entry.key == key)?;
        let request = request(
            TURN_STEER,
            "turn/steer",
            obj([
                ("threadId", s(self.thread.as_deref()?)),
                ("expectedTurnId", s(self.turn.as_deref()?)),
                (
                    "input",
                    super::super::images::input(&entry.prompt, &entry.text),
                ),
            ]),
        );
        self.queue_steer_turn = self.turn.clone();
        self.queue_flight = Some((key, true));
        Some(request)
    }

    pub(in crate::app::agent) fn accept_queued_start(&mut self) {
        if let Some((key, false)) = self.queue_flight {
            self.queue.retain(|entry| entry.key != key);
            self.queue_flight = None;
        }
    }

    pub(in crate::app::agent) fn receive_steer(&mut self, value: &Json) -> (Vec<Json>, bool) {
        let Some((key, true)) = self.queue_flight else {
            return (Vec::new(), false);
        };
        self.queue_flight = None;
        // A stale-turn response is an error too: leave the text available for a
        // deliberate retry instead of silently starting a different turn.
        let expected = self.queue_steer_turn.take();
        let accepted = value.get("error").is_none()
            && value.get("result").and_then(|v| at(v, "turnId")) == expected.as_deref()
            && value.get("result").and_then(|v| at(v, "turnId")).is_some();
        if accepted {
            if let Some(index) = self.queue.iter().position(|entry| entry.key == key) {
                let entry = self.queue.remove(index).expect("located queue entry");
                self.add(Role::User, entry.text);
            }
        } else {
            self.queue_paused = true;
            let detail = value
                .get("error")
                .and_then(error_message)
                .unwrap_or(t!("agent-protocol-error"));
            self.report_error(detail, false);
        }
        (Vec::new(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn working() -> Session {
        let mut session = Session {
            initialized: true,
            ..Session::default()
        };
        session.begin_test_turn("first");
        session
    }
    fn receive(session: &mut Session, raw: &str) -> Vec<Json> {
        session
            .receive(Path::new("."), &Json::parse(raw).unwrap())
            .0
    }
    const DONE: &str = r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"fixture","status":"completed"}}}"#;

    #[test]
    fn type_ahead_protects_the_initial_unacknowledged_prompt_on_disconnect() {
        let mut session = Session::default();
        session.prompt(
            Path::new("."),
            "first".into(),
            "first with context".into(),
            false,
        );
        assert!(session.enqueue("second".into(), "second".into()));
        assert_eq!(session.queue.len(), 2);
        assert!(session.queued_in_flight(session.queue[0].key));
        session.disconnected();
        assert_eq!(session.queue[0].text, "first");
        assert_eq!(session.queue[0].prompt, "first with context");
        assert_eq!(session.queue[1].text, "second");
    }

    #[test]
    fn queued_prompts_are_fifo_and_only_removed_after_acknowledgement() {
        let mut session = working();
        session.enqueue("second".into(), "second with context".into());
        session.enqueue("third".into(), "third".into());
        let next = receive(&mut session, DONE);
        assert_eq!(next.len(), 1);
        assert_eq!(at(&next[0], "method"), Some("turn/start"));
        assert!(next[0].compact().contains("second with context"));
        assert_eq!(session.queue.len(), 2);
        assert!(receive(&mut session, DONE).is_empty());
        receive(
            &mut session,
            r#"{"id":3,"result":{"turn":{"id":"second"}}}"#,
        );
        assert_eq!(session.queue.len(), 1);
        assert_eq!(session.sent_text(), Some("second"));
        let next = receive(
            &mut session,
            r#"{"method":"turn/completed","params":{"threadId":"fixture","turn":{"id":"second","status":"completed"}}}"#,
        );
        assert_eq!(next.len(), 1);
        assert!(next[0].compact().contains("third"));
    }

    #[test]
    fn late_start_ack_does_not_consume_the_next_queued_prompt() {
        let mut session = working();
        session.enqueue("second".into(), "second".into());
        receive(&mut session, DONE);
        assert!(session.waiting());
        receive(
            &mut session,
            r#"{"id":3,"result":{"turn":{"id":"fixture"}}}"#,
        );
        assert!(session.waiting());
        assert_eq!(session.queue.len(), 1);
        receive(
            &mut session,
            r#"{"id":3,"result":{"turn":{"id":"second-turn"}}}"#,
        );
        assert!(!session.waiting());
        assert!(session.queue.is_empty());
    }

    #[test]
    fn steer_uses_expected_turn_and_never_interrupts_or_consumes_another_entry() {
        let mut session = working();
        session.enqueue("later".into(), "later".into());
        session.enqueue(
            "change direction".into(),
            "change direction with context".into(),
        );
        let key = session.queue[1].key;
        let request = session.steer_queued(Path::new("."), key).unwrap();
        assert_eq!(at(&request, "method"), Some("turn/steer"));
        assert_eq!(
            request.get("params").and_then(|p| at(p, "expectedTurnId")),
            Some("fixture")
        );
        assert!(request.compact().contains("with context"));
        assert!(!session.can_steer(key));
        session.remove_queued(key);
        assert_eq!(session.queue.len(), 2);
        receive(&mut session, r#"{"id":13,"result":{"turnId":"fixture"}}"#);
        assert_eq!(session.queue.len(), 1);
        assert_eq!(session.queue[0].text, "later");
        assert_eq!(session.sent_text(), Some("change direction"));
        assert!(session.started());
        assert!(receive(&mut session, r#"{"id":13,"result":{"turnId":"fixture"}}"#).is_empty());
    }

    #[test]
    fn late_steer_ack_is_accepted_after_completion_without_duplicate_delivery() {
        let mut session = working();
        session.enqueue("steer".into(), "steer".into());
        session.enqueue("next".into(), "next".into());
        session
            .steer_queued(Path::new("."), session.queue[0].key)
            .unwrap();
        assert!(receive(&mut session, DONE).is_empty());
        let next = receive(&mut session, r#"{"id":13,"result":{"turnId":"fixture"}}"#);
        assert_eq!(session.queue.len(), 1);
        assert_eq!(session.queue[0].text, "next");
        assert_eq!(next.len(), 1);
    }

    #[test]
    fn failed_steer_preserves_queue_and_does_not_finish_the_active_turn() {
        let mut session = working();
        session.enqueue("keep me".into(), "keep context".into());
        let key = session.queue[0].key;
        session.steer_queued(Path::new("."), key).unwrap();
        receive(
            &mut session,
            r#"{"id":13,"error":{"message":"stale turn"}}"#,
        );
        assert!(session.started());
        assert_eq!(session.queue[0].prompt, "keep context");
        assert!(session.can_steer(key));
        assert!(receive(&mut session, DONE).is_empty());
        assert!(session.steer_queued(Path::new("."), key).is_some());
    }

    #[test]
    fn stopped_failed_or_disconnected_turns_never_auto_drain_the_queue() {
        for status in ["failed", "interrupted"] {
            let mut session = working();
            session.enqueue("keep".into(), "keep".into());
            let done = DONE.replace("completed\"}", &format!("{status}\"}}"));
            assert!(receive(&mut session, &done).is_empty());
            assert_eq!(session.queue.len(), 1);
            assert!(session.advance_queue(Path::new(".")).is_none());
        }
        let mut session = working();
        session.enqueue("keep".into(), "keep".into());
        session.disconnected();
        assert_eq!(session.queue.len(), 1);
        assert!(session.advance_queue(Path::new(".")).is_none());
        let mut resumed = Session::default();
        resumed.inherit_queue(&mut session);
        assert_eq!(resumed.queue[0].text, "keep");
        assert!(resumed.queue_paused);
    }

    #[test]
    fn rejected_queued_start_can_be_removed_or_explicitly_retried() {
        let mut session = working();
        session.enqueue("keep".into(), "keep".into());
        receive(&mut session, DONE);
        receive(&mut session, r#"{"id":3,"error":{"message":"busy"}}"#);
        assert_eq!(session.queue.len(), 1);
        assert!(!session.busy());
        assert!(session.advance_queue(Path::new(".")).is_none());
        let key = session.queue[0].key;
        assert!(session.can_steer(key));
        session.remove_queued(key);
        assert!(session.queue.is_empty());
    }

    #[test]
    fn queue_limit_rejects_without_replacing_existing_entries() {
        let mut session = working();
        for index in 0..MAX_QUEUED {
            assert!(session.enqueue(index.to_string(), index.to_string()));
        }
        assert!(!session.enqueue("overflow".into(), "overflow".into()));
        assert_eq!(session.queue.len(), MAX_QUEUED);
        assert_eq!(session.queue[0].text, "0");
    }
}
