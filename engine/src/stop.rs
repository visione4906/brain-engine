//! STOP, soft tier (spec 9). The hard tier is deferred with the body: it
//! needs a "here" to have gone wrong in.
//!
//! WARN when the situation matches cases that FAILED for operators at the
//! same stage AND binding constraint. The list is computed from the case
//! base directly and NEVER from the ranking, so a scoring bug cannot
//! silence it. That independence is the whole design of this module.

use crate::matching::CaseBase;
use crate::model::case::OutcomeClass;
use crate::model::situation::{Constraint, Situation};

#[derive(Debug, Clone, PartialEq)]
pub struct StopWarning {
    pub case_id: String,
    pub reason: String,
}

pub fn warnings(s: &Situation, base: &CaseBase) -> Vec<StopWarning> {
    base.0
        .iter()
        .filter(|c| c.outcome_class == OutcomeClass::Failed)
        .filter(|c| c.stage == s.stage)
        .filter(|c| {
            s.binding_constraint != Constraint::NotStated
                && c.binding_constraint == s.binding_constraint
        })
        .map(|c| StopWarning {
            case_id: c.id.clone(),
            reason: format!(
                "FAILED at the same stage ({}) with the same binding constraint ({})",
                c.stage.wire(),
                c.binding_constraint.wire()
            ),
        })
        .collect()
}
