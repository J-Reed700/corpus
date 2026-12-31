//! Model roles, their canonical metadata descriptor ([`RoleSpec`]), and
//! model-selection origins.
//!
//! Centralizing per-role identifiers, user-facing phrases, and capability flags
//! in [`ModelRole::spec`] eliminates scattered `match role` tables across
//! diagnostics, activity reporting, warm-up, and refusal messages.

use serde::{Deserialize, Serialize};

/// The work a model is asked for. A role is not part of a loaded model's
/// identity: two roles that resolve to the same model share one instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelRole {
    Chat,
    Utility,
    Router,
    Learning,
    Maintenance,
    /// The final grounded audit of a lesson's claims before it publishes
    /// (lesson claim review §14). The one role that may name a cloud model.
    Verifier,
}

/// Static metadata describing a [`ModelRole`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleSpec {
    /// Canonical wire / log identifier (`"chat"`, `"utility"`, ...).
    pub id: &'static str,
    /// Activity-view loading phrase (`"for chat"`, `"for quick tasks"`, ...).
    pub activity_phrase: &'static str,
    /// Sentence subject describing work under this role (`"This chat"`, ...).
    pub subject: &'static str,
    /// Purpose phrase placed after a model name (`"for this chat"`, ...).
    pub purpose: &'static str,
    /// Optional dedicated settings-role label (`Some("Learning")`,
    /// `Some("Verifier")`) used in refusal copy ("Your Learning model, ...").
    pub dedicated_label: Option<&'static str>,
    /// Optional origin associated with dedicated settings-role selection.
    pub dedicated_origin: Option<ModelOrigin>,
    /// Whether this role can be prewarmed ahead of first demand.
    pub supports_warmup: bool,
    /// Whether this role permits cloud models directly in its settings slot.
    pub allows_cloud_role_slot: bool,
}

impl ModelRole {
    /// Every defined [`ModelRole`] in canonical order.
    pub const ALL: [ModelRole; 6] = [
        ModelRole::Chat,
        ModelRole::Utility,
        ModelRole::Router,
        ModelRole::Learning,
        ModelRole::Maintenance,
        ModelRole::Verifier,
    ];

    /// Canonical metadata descriptor for this role.
    pub const fn spec(self) -> RoleSpec {
        match self {
            ModelRole::Chat => RoleSpec {
                id: "chat",
                activity_phrase: "for chat",
                subject: "This chat",
                purpose: "for this chat",
                dedicated_label: None,
                dedicated_origin: None,
                supports_warmup: true,
                allows_cloud_role_slot: false,
            },
            ModelRole::Utility => RoleSpec {
                id: "utility",
                activity_phrase: "for quick tasks",
                subject: "This work",
                purpose: "as the utility model",
                dedicated_label: None,
                dedicated_origin: None,
                supports_warmup: true,
                allows_cloud_role_slot: false,
            },
            ModelRole::Router => RoleSpec {
                id: "router",
                activity_phrase: "for routing questions",
                subject: "This work",
                purpose: "as the router model",
                dedicated_label: None,
                dedicated_origin: None,
                supports_warmup: false,
                allows_cloud_role_slot: false,
            },
            ModelRole::Learning => RoleSpec {
                id: "learning",
                activity_phrase: "for Learning",
                subject: "Learning work",
                purpose: "as the Learning model",
                dedicated_label: Some("Learning"),
                dedicated_origin: Some(ModelOrigin::LearningRole),
                supports_warmup: true,
                allows_cloud_role_slot: true,
            },
            ModelRole::Maintenance => RoleSpec {
                id: "maintenance",
                activity_phrase: "for upkeep",
                subject: "This work",
                purpose: "for this work",
                dedicated_label: None,
                dedicated_origin: None,
                supports_warmup: false,
                allows_cloud_role_slot: false,
            },
            ModelRole::Verifier => RoleSpec {
                id: "verifier",
                activity_phrase: "for checking statements",
                subject: "The Verifier audit",
                purpose: "as the Verifier model",
                dedicated_label: Some("Verifier"),
                dedicated_origin: Some(ModelOrigin::VerifierRole),
                supports_warmup: false,
                allows_cloud_role_slot: true,
            },
        }
    }

    /// The role's canonical wire / diagnostic identifier.
    pub const fn as_str(self) -> &'static str {
        self.spec().id
    }
}

/// Why a turn or job runs on the model it runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelOrigin {
    /// The chat model set in Settings.
    Default,
    /// The chat's own choice.
    ChatOverride,
    /// This request only; nothing is persisted.
    RequestOverride,
    /// The Learning model set in Settings.
    LearningRole,
    /// The Verifier model set in Settings.
    VerifierRole,
}

impl ModelOrigin {
    /// Dedicated settings-role label when this origin names a dedicated role.
    pub const fn dedicated_label(self) -> Option<&'static str> {
        match self {
            ModelOrigin::LearningRole => ModelRole::Learning.spec().dedicated_label,
            ModelOrigin::VerifierRole => ModelRole::Verifier.spec().dedicated_label,
            ModelOrigin::Default | ModelOrigin::ChatOverride | ModelOrigin::RequestOverride => None,
        }
    }
}
