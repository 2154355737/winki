//! Model discovery and the permission profiles supported by Winc.

use super::{MODEL_LIST, at, obj, request, s};
use winc_config::Json;
use winc_i18n::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Permission {
    #[default]
    Workspace,
    ReadOnly,
    UnattendedWorkspace,
    FullAccess,
}

impl Permission {
    pub(in crate::app::agent) fn for_new_chat(self, config: &winc_config::Config) -> Self {
        use winc_config::AgentPermission as P;
        match config.agent_default_permission {
            Some(P::ReadOnly) => Self::ReadOnly,
            Some(P::Workspace) => Self::Workspace,
            Some(P::UnattendedWorkspace) => Self::UnattendedWorkspace,
            Some(P::FullAccess) => Self::FullAccess,
            None => self.safe_default(),
        }
    }

    pub(crate) fn safe_default(self) -> Self {
        if self == Self::ReadOnly {
            Self::ReadOnly
        } else {
            Self::Workspace
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Workspace => t!("agent-permission-workspace"),
            Self::ReadOnly => t!("agent-permission-read-only"),
            Self::UnattendedWorkspace => t!("agent-permission-unattended"),
            Self::FullAccess => t!("agent-permission-full-access"),
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Workspace => t!("agent-permission-workspace-description"),
            Self::ReadOnly => t!("agent-permission-read-only-description"),
            Self::UnattendedWorkspace => t!("agent-permission-unattended-description"),
            Self::FullAccess => t!("agent-permission-full-access-description"),
        }
    }

    pub(super) fn thread_sandbox(self) -> &'static str {
        match self {
            Self::Workspace | Self::UnattendedWorkspace => "workspace-write",
            Self::ReadOnly => "read-only",
            Self::FullAccess => "danger-full-access",
        }
    }

    fn sandbox_type(self) -> &'static str {
        match self {
            Self::Workspace | Self::UnattendedWorkspace => "workspaceWrite",
            Self::ReadOnly => "readOnly",
            Self::FullAccess => "dangerFullAccess",
        }
    }

    pub(super) fn approval_policy(self) -> &'static str {
        match self {
            Self::Workspace => "on-request",
            Self::ReadOnly | Self::UnattendedWorkspace | Self::FullAccess => "never",
        }
    }

    pub(in crate::app::agent) fn accepts(self, result: &Json) -> bool {
        result.get("sandbox").and_then(|value| at(value, "type")) == Some(self.sandbox_type())
            && at(result, "approvalPolicy") == Some(self.approval_policy())
            && at(result, "approvalsReviewer").is_none_or(|r| r == "user")
    }

    pub(super) fn sandbox_policy(self) -> Json {
        if self == Self::FullAccess {
            return obj([("type", s(self.sandbox_type()))]);
        }
        obj([
            ("type", s(self.sandbox_type())),
            ("networkAccess", Json::Bool(false)),
        ])
    }
}

#[derive(Clone)]
pub(crate) struct Model {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) efforts: Vec<String>,
    pub(crate) is_default: bool,
    default_effort: Option<String>,
}

pub(crate) fn effort_label(effort: &str) -> &str {
    match effort {
        "none" => t!("agent-effort-none"),
        "minimal" => t!("agent-effort-minimal"),
        "low" => t!("agent-effort-low"),
        "medium" => t!("agent-effort-medium"),
        "high" => t!("agent-effort-high"),
        "xhigh" => t!("agent-effort-xhigh"),
        "max" => t!("agent-effort-max"),
        "ultra" => t!("agent-effort-ultra"),
        other => other,
    }
}

pub(super) fn valid_effort(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 64 && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Default)]
pub(crate) enum ModelCatalog {
    #[default]
    Idle,
    Loading,
    Ready,
    Unavailable,
}

#[derive(Default)]
pub(crate) struct Preferences {
    pub(crate) permission: Permission,
    pub(crate) catalog: ModelCatalog,
    pub(crate) models: std::rc::Rc<Vec<Model>>,
    pub(crate) default_model: Option<String>,
    pub(super) configured_effort: Option<String>,
    selected: Option<(Model, Option<String>)>,
    pages: u8,
}

impl Preferences {
    pub(in crate::app::agent) fn model_id(&self) -> Option<&str> {
        self.selected
            .as_ref()
            .map(|(model, _)| model.id.as_str())
            .or(self.default_model.as_deref())
    }

    pub(crate) fn model_label(&self) -> &str {
        self.selected
            .as_ref()
            .map(|(m, _)| m.label.as_str())
            .or_else(|| {
                let id = self.default_model.as_deref()?;
                Some(
                    self.models
                        .iter()
                        .find(|model| model.id == id)
                        .map_or(id, |model| &model.label),
                )
            })
            .unwrap_or(t!("agent-model-default"))
    }

    pub(crate) fn model_checked(&self, index: Option<usize>) -> bool {
        match (&self.selected, index) {
            (None, None) => true,
            (Some((selected, _)), Some(index)) => {
                self.models.get(index).is_some_and(|m| m.id == selected.id)
            }
            _ => false,
        }
    }

    pub(crate) fn effort_checked(&self, model: usize, effort: usize) -> bool {
        self.model_checked(Some(model))
            && self.models[model]
                .efforts
                .get(effort)
                .is_some_and(|effort| self.active_effort() == Some(effort.as_str()))
    }

    pub(crate) fn model_menu_title(&self, index: usize) -> String {
        let model = &self.models[index];
        let effort = if self.model_checked(Some(index)) {
            self.active_effort()
        } else {
            model.default_effort.as_deref()
        };
        if let Some(effort) = effort {
            format!("{} · {}", model.label, effort_label(effort))
        } else {
            model.label.clone()
        }
    }

    pub(crate) fn select_model(&mut self, index: Option<usize>) {
        match index {
            None => self.selected = None,
            Some(index) if let Some(model) = self.models.get(index) => {
                self.selected = Some((model.clone(), None))
            }
            _ => {}
        }
    }

    pub(crate) fn select_effort(&mut self, model: usize, effort: usize) {
        if let Some(model) = self.models.get(model)
            && let Some(effort) = model.efforts.get(effort)
        {
            self.selected = Some((model.clone(), Some(effort.clone())));
        }
    }

    pub(crate) fn active_effort(&self) -> Option<&str> {
        match &self.selected {
            Some((model, selected)) => selected.as_deref().or(model.default_effort.as_deref()),
            None => self.configured_effort.as_deref().or_else(|| {
                let id = self.default_model.as_deref()?;
                self.models
                    .iter()
                    .find(|m| m.id == id)?
                    .default_effort
                    .as_deref()
            }),
        }
    }

    pub(super) fn turn_model(&self) -> Json {
        self.selected
            .as_ref()
            .map(|(m, _)| &m.id)
            .or(self.default_model.as_ref())
            .map_or(Json::Null, |id| s(id))
    }

    pub(super) fn turn_effort(&self) -> Json {
        // Null preserves the App Server's sticky setting. Use the known
        // default explicitly when switching back from another model/effort.
        self.active_effort().map_or(Json::Null, s)
    }

    pub(in crate::app) fn disconnect(&mut self) {
        self.catalog = ModelCatalog::Unavailable;
        self.default_model = None;
        self.configured_effort = None;
        self.models = Default::default();
        self.pages = 0;
    }

    pub(super) fn receive_models(&mut self, response: &Json) -> Option<Json> {
        let Some(models) = response
            .get("result")
            .and_then(|r| r.get("data"))
            .and_then(Json::as_array)
        else {
            self.models = Default::default();
            self.pages = 0;
            self.catalog = ModelCatalog::Unavailable;
            return None;
        };
        for model in models.iter().take(100) {
            let Some(id) = at(model, "model").filter(|id| {
                !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
            }) else {
                continue;
            };
            if model.get("hidden").and_then(Json::as_bool) == Some(true)
                || self.models.iter().any(|m| m.id == id)
            {
                continue;
            }
            let label = at(model, "displayName")
                .filter(|v| {
                    !v.trim().is_empty() && v.len() <= 128 && !v.chars().any(char::is_control)
                })
                .unwrap_or(id);
            let mut efforts = Vec::<String>::new();
            for option in model
                .get("supportedReasoningEfforts")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .take(32)
            {
                if let Some(value) = at(option, "reasoningEffort").filter(|v| valid_effort(v))
                    && !efforts.iter().any(|e| e == value)
                {
                    efforts.push(value.to_owned());
                }
            }
            std::rc::Rc::make_mut(&mut self.models).push(Model {
                id: id.to_owned(),
                label: label.to_owned(),
                efforts,
                is_default: model.get("isDefault").and_then(Json::as_bool) == Some(true),
                default_effort: at(model, "defaultReasoningEffort")
                    .filter(|v| valid_effort(v))
                    .map(str::to_owned),
            });
        }
        self.pages += 1;
        if self.pages < 4
            && let Some(cursor) = response
                .get("result")
                .and_then(|r| at(r, "nextCursor"))
                .filter(|v| !v.is_empty() && v.len() <= 1024)
        {
            return Some(model_request(Some(cursor)));
        }
        self.catalog = ModelCatalog::Ready;
        None
    }
}

pub(super) fn model_request(cursor: Option<&str>) -> Json {
    request(
        MODEL_LIST,
        "model/list",
        obj([
            ("includeHidden", Json::Bool(false)),
            ("limit", Json::Number(100.0)),
            ("cursor", cursor.map_or(Json::Null, s)),
        ]),
    )
}
