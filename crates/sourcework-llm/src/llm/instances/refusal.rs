//! What a model refusal says: the true cause, with the numbers, and the fix.

use sourcework_core::application::ports::llm_port::{ModelOrigin, ModelRole};
use sourcework_core::domain::models::model_ref::ModelRef;
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::text::{capitalize_first, group_digits};

/// The window a model has, as a refusal describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Saved for the model in Settings → Models & AI → Models & Roles.
    Set(u32),
    /// What the bundled server running now came up with.
    Running(u32),
    /// What a server Sourcework does not run reports.
    Reported(u32),
    /// What the model was trained for, which it launches with when no window
    /// is saved for it.
    Trained(u32),
}

/// Log a refusal of `model`, or of a role that names none, as
/// `model.refused` and return it.
pub fn refused(
    role: ModelRole,
    model: Option<&ModelRef>,
    reason_code: &'static str,
    error: AppError,
) -> AppError {
    tracing::warn!(
        role = ?role,
        model = model.map(tracing::field::display),
        reason_code,
        error = %error,
        "model.refused"
    );
    error
}

/// The refusal for a model whose window is smaller than the work's `floor`.
pub fn window_too_small(role: ModelRole, name: &str, floor: u32, window: Window) -> AppError {
    let needs = format!(
        "{} needs a context window of at least {} tokens.",
        subject(role),
        group_digits(floor.into())
    );
    let model = model_phrase(role, name);
    let message = match window {
        Window::Set(set) => format!(
            "{needs} {model} is set to {} in Settings → Models & AI → Models & Roles. Set it to {} or more, or {}.",
            group_digits(set.into()),
            group_digits(floor.into()),
            larger(role)
        ),
        Window::Running(running) => format!(
            "{needs} {model} is running with {}. Set its context window to {} or more in \
             Settings → Models & AI → Models & Roles, or {}.",
            group_digits(running.into()),
            group_digits(floor.into()),
            larger(role)
        ),
        Window::Trained(trained) => format!(
            "{needs} {model} was trained for {} tokens. Set its context window to {} or more in \
             Settings → Models & AI → Models & Roles (a stretched window costs some quality), or {}.",
            group_digits(trained.into()),
            group_digits(floor.into()),
            larger(role)
        ),
        Window::Reported(reported) => format!(
            "{needs} {model} has a window of {}. {}.",
            group_digits(reported.into()),
            capitalize_first(&larger(role))
        ),
    };
    AppError::WindowTooSmall(message)
}

/// The refusal for work that needs tools from a model that cannot call them.
pub fn no_tools(role: ModelRole, name: &str) -> AppError {
    AppError::InvalidConfig(format!(
        "{name} cannot call tools, and {} needs them. Choose a tool-capable model {}.",
        subject(role).to_lowercase(),
        purpose(role)
    ))
}

/// The refusal for a model whose downloaded row is gone.
pub fn not_downloaded(role: ModelRole, origin: ModelOrigin, model_id: &str) -> AppError {
    AppError::AiModelsNotInstalled(
        if let Some(label) = role
            .spec()
            .dedicated_label
            .or_else(|| origin.dedicated_label())
        {
            format!(
                "Your {label} model, {model_id}, is not downloaded any more. Choose one in \
                 Settings → Models & AI → Models & Roles."
            )
        } else if origin == ModelOrigin::ChatOverride {
            format!("This chat is set to {model_id}, which is no longer downloaded.")
        } else {
            format!(
                "{model_id} is not downloaded any more. Download it in Settings → Models & AI → Catalog or pick \
                 another model."
            )
        },
    )
}

/// What the work a model is wanted for is called, as a sentence's subject.
fn subject(role: ModelRole) -> &'static str {
    role.spec().subject
}

/// What a model is wanted for, after its name.
fn purpose(role: ModelRole) -> &'static str {
    role.spec().purpose
}

fn model_phrase(role: ModelRole, name: &str) -> String {
    match role.spec().dedicated_label {
        Some(label) => format!("Your {label} model, {name},"),
        None => name.to_owned(),
    }
}

fn larger(role: ModelRole) -> String {
    match role.spec().dedicated_label {
        Some(label) => format!("choose a larger {label} model"),
        None => format!("choose a larger model {}", role.spec().purpose),
    }
}
