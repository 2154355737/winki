//! Codex's structured questions and the redacted transcript of submitted answers.

use super::{Json, MAX_TEXT, at, obj, s, utf8_end};
use crate::field::TextField;

pub(crate) struct OptionLabel {
    pub(crate) label: String,
    pub(crate) description: String,
}

pub(crate) struct Question {
    id: String,
    secret: bool,
    pub(crate) prompt: String,
    pub(crate) options: Vec<OptionLabel>,
    pub(crate) selected: Option<usize>,
    pub(crate) field: Option<TextField>,
}

impl Question {
    fn parse(value: &Json) -> Option<Self> {
        let id = at(value, "id").filter(|id| !id.is_empty())?.to_owned();
        at(value, "header")?;
        let prompt = at(value, "question")
            .filter(|text| !text.trim().is_empty())?
            .to_owned();
        let options = match value.get("options") {
            None | Some(Json::Null) => Vec::new(),
            Some(value) => value
                .as_array()?
                .iter()
                .map(|entry| {
                    Some(OptionLabel {
                        label: at(entry, "label")
                            .filter(|s| !s.trim().is_empty())?
                            .to_owned(),
                        description: at(entry, "description")?.to_owned(),
                    })
                })
                .collect::<Option<Vec<_>>>()?,
        };
        let flag = |name| value.get(name).map_or(Some(false), Json::as_bool);
        let other = flag("isOther")?;
        let free = options.is_empty() || other;
        let masked = flag("isSecret")?;
        Some(Self {
            id,
            secret: masked,
            prompt,
            options,
            selected: None,
            field: free.then(|| {
                if masked {
                    TextField::masked()
                } else {
                    TextField::default()
                }
            }),
        })
    }

    pub(in crate::app) fn select(&mut self, index: usize) {
        if index < self.options.len() {
            self.selected = Some(index);
            if let Some(field) = &mut self.field {
                // Drop the previous text (and its undo history) when replacing it with a choice.
                *field = if field.is_masked() {
                    TextField::masked()
                } else {
                    TextField::default()
                };
            }
        }
    }

    fn answer(&self) -> Option<&str> {
        let text = self.field.as_ref().map_or("", |f| f.text());
        if !text.trim().is_empty() {
            return (text.len() <= MAX_TEXT).then_some(text);
        }
        Some(&self.options.get(self.selected?)?.label)
    }

    fn display_answer(&self, answer: &str) -> String {
        if self.secret {
            return "•••".into();
        }
        let is_free_text = self
            .field
            .as_ref()
            .is_some_and(|f| !f.text().trim().is_empty());
        if !is_free_text
            && let Some(option) = self.selected.and_then(|index| self.options.get(index))
            && !option.description.trim().is_empty()
        {
            return format!("{answer} – {}", option.description);
        }
        answer.into()
    }
}

pub(crate) struct AnsweredQuestion {
    pub(crate) prompt: String,
    pub(crate) answer: String,
}

pub(crate) struct UserInput {
    pub(crate) key: u64,
    pub(crate) questions: Vec<Question>,
    pub(crate) page: usize,
}

impl UserInput {
    pub(super) fn parse(key: u64, params: &Json) -> Option<Self> {
        let questions = params.get("questions")?;
        let values = questions.as_array()?;
        if values.is_empty()
            || questions.compact().len() > MAX_TEXT
            || at(params, "itemId")?.is_empty()
        {
            return None;
        }
        let mut ids = std::collections::HashSet::new();
        let questions = values
            .iter()
            .map(|value| {
                let question = Question::parse(value)?;
                ids.insert(at(value, "id")?).then_some(question)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            key,
            questions,
            page: 0,
        })
    }

    pub(crate) fn complete(&self) -> bool {
        self.questions
            .iter()
            .all(|question| question.answer().is_some())
    }

    pub(crate) fn can_visit(&self, target: usize) -> bool {
        self.page.checked_sub(1) == Some(target)
            || (target == self.page + 1
                && target < self.questions.len()
                && self.questions[self.page].answer().is_some())
    }

    pub(super) fn submission(&self, id: Json) -> Option<(Json, Vec<AnsweredQuestion>)> {
        let mut transcript = Vec::with_capacity(self.questions.len());
        // Reserve every prompt before allocating space for displayed answers.
        let mut room = MAX_TEXT.saturating_sub(self.questions.iter().map(|q| q.prompt.len()).sum());
        let answers = self
            .questions
            .iter()
            .map(|question| {
                let answer = question.answer()?;
                let mut shown = question.display_answer(answer);
                let share = room / (self.questions.len() - transcript.len());
                if shown.len() > share {
                    shown.truncate(utf8_end(&shown, share.saturating_sub("…".len())));
                    if share >= "…".len() {
                        shown.push('…');
                    }
                }
                room -= shown.len();
                transcript.push(AnsweredQuestion {
                    prompt: question.prompt.clone(),
                    answer: shown,
                });
                Some((
                    question.id.clone(),
                    obj([("answers", Json::Array(vec![s(answer)]))]),
                ))
            })
            .collect::<Option<_>>()?;
        Some((
            obj([
                ("id", id),
                ("result", obj([("answers", Json::Object(answers))])),
            ]),
            transcript,
        ))
    }
}
