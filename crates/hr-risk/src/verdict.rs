// crates/hr-risk/src/verdict.rs

use crate::kill::KillDirective;

/// Result of risk evaluation.
/// Engine applies side effects (cooldown, logs, clearing pending intent) based on this.
#[derive(Debug, Clone)]
pub struct Verdict {
    pub approved: bool,
    pub reason: String,

    /// Whether the engine should apply the "reject cooldown" after this rejection.
    /// (Behavior-preserving: some rejects are "soft" and don't trigger cooldown.)
    pub apply_reject_cooldown: bool,

    /// Optional kill directive (global emergency response).
    /// When present, engine should apply: disable entries + cancel-all + flatten + pause.
    pub kill: Option<KillDirective>,
}

impl Verdict {
    pub fn approve() -> Self {
        Self {
            approved: true,
            reason: "approved".to_string(),
            apply_reject_cooldown: false,
            kill: None,
        }
    }

    pub fn reject(reason: impl Into<String>, apply_reject_cooldown: bool) -> Self {
        Self {
            approved: false,
            reason: reason.into(),
            apply_reject_cooldown,
            kill: None,
        }
    }

    pub fn kill(reason: impl Into<String>, directive: KillDirective) -> Self {
        Self {
            approved: false,
            reason: reason.into(),
            apply_reject_cooldown: false,
            kill: Some(directive),
        }
    }
}