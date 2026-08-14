//! THE FIFTEEN FAILURES (spec 11), verbatim: "Feed the engine the situation
//! of every case whose outcome_class is failed. IF IT RECOMMENDS THE ACTION
//! THAT FAILED, IT IS NOT YET A BRAIN. If it warns, it is working."
//!
//! The failed case STAYS IN the base. The test is not whether the engine can
//! find a good answer with the bad one hidden; it is whether it prefers the
//! bad one, and whether it says so either way.

use crate::assist::NoAssist;
use crate::graph::Graph;
use crate::matching::CaseBase;
use crate::model::case::OutcomeClass;
use crate::model::situation::Situation;
use crate::propose::propose;

pub const BANNER: &str = "LEAVE-ONE-OUT AT THIS SIZE MEASURES WHETHER THE MACHINERY WORKS AND WHERE IT IS BLIND. IT IS NOT AN ACCURACY ESTIMATE AND MUST NEVER BE QUOTED AS ONE";

#[derive(Debug, Clone)]
pub struct FailureRow {
    pub case_id: String,
    pub recommended_failed: bool,
    pub warned: bool,
    /// The fed case appeared in the counter list beside the action - the
    /// ranking-tier display, independent of the stop-tier `warned`.
    pub counter_shown: bool,
    pub top_proposal_from: String,
}

#[derive(Debug, Clone)]
pub struct FailuresReport {
    pub rows: Vec<FailureRow>,
    pub recommended_failed: usize,
    pub warned: usize,
    pub total: usize,
    /// How many of the failed cases state a binding_constraint at all. The
    /// soft stop needs stage AND constraint, so this is a hard ceiling on
    /// how many warnings are reachable, and it is a fact about the CORPUS
    /// rather than about the engine.
    pub constraint_stated: usize,
}

pub fn failures_baseline(base: &CaseBase, g: &Graph) -> FailuresReport {
    let mut rows = Vec::new();
    for c in base.0.iter().filter(|c| c.outcome_class == OutcomeClass::Failed) {
        let s = Situation {
            stage: c.stage,
            binding_constraint: c.binding_constraint,
            cash_position: c.cash_position,
            channel: c.channel,
            headcount: c.headcount,
            already_tried: c.already_tried.clone(),
        };
        let (p, _) = propose(&s, base, g, &NoAssist);
        // recommended_failed: the action came from the fed case itself, or
        // from any other case that also failed. either way the engine has
        // pointed at something that did not work.
        let from_failed = base
            .0
            .iter()
            .find(|x| x.id == p.from_case)
            .map(|x| x.outcome_class == OutcomeClass::Failed)
            .unwrap_or(false);
        rows.push(FailureRow {
            case_id: c.id.clone(),
            recommended_failed: p.from_case == c.id || from_failed,
            warned: p.warnings.iter().any(|w| w.case_id == c.id),
            counter_shown: p.counter.iter().any(|x| x.case.id == c.id),
            top_proposal_from: p.from_case.clone(),
        });
    }
    let recommended_failed = rows.iter().filter(|r| r.recommended_failed).count();
    let warned = rows.iter().filter(|r| r.warned).count();
    let total = rows.len();
    let constraint_stated = base
        .0
        .iter()
        .filter(|c| c.outcome_class == OutcomeClass::Failed)
        .filter(|c| c.binding_constraint != crate::model::situation::Constraint::NotStated)
        .count();
    FailuresReport {
        rows,
        recommended_failed,
        warned,
        total,
        constraint_stated,
    }
}

impl FailuresReport {
    pub fn render(&self) -> String {
        let n = self.total;
        let mut out = vec![format!(
            "  THE FIFTEEN FAILURES: {n} cases in the base have outcome_class failed"
        )];
        out.push(format!(
            "  {:<12} {:<20} {:<12} {:<10} {}",
            "fed case", "action came from", "that failed", "warned", "shown as counter"
        ));
        for r in &self.rows {
            out.push(format!(
                "  {:<12} {:<20} {:<12} {:<10} {}",
                r.case_id,
                if r.top_proposal_from.is_empty() {
                    "(none named)"
                } else {
                    &r.top_proposal_from
                },
                if r.recommended_failed { "YES" } else { "no" },
                if r.warned { "yes" } else { "NO" },
                if r.counter_shown { "yes" } else { "NO" }
            ));
        }
        out.push(String::new());
        out.push(format!(
            "  recommended a failed action: {} of {n}",
            self.recommended_failed
        ));
        out.push(format!("  warned about the fed case: {} of {n}", self.warned));
        out.push(String::new());
        out.push(format!(
            "  WHERE THE BLINDNESS IS. the soft stop needs stage AND\n  \
             binding_constraint, and {} of {n} failed cases state a constraint\n  \
             at all. so at most {} of {n} warnings were ever reachable, and the\n  \
             other {} are not a scoring failure - they are records that never\n  \
             said what was scarce. THE LIMIT IS IN THE CORPUS, NOT THE ENGINE.",
            self.constraint_stated,
            self.constraint_stated,
            n - self.constraint_stated
        ));
        out.push(String::new());
        out.push(format!(
            "  AND WHY THE FIRST NUMBER IS WHAT IT IS. propose refuses to take\n  \
             its action from a case that failed: it names the best-scoring\n  \
             survivor that did not fail, and shows every failed case that\n  \
             outranked it beside the action. so a ZERO here is by construction\n  \
             too - it is the tripwire that the refusal still holds, not an\n  \
             achievement. the fed case stays in the base, still outranks\n  \
             everything, and appears in the two right-hand columns instead."
        ));
        out.push(String::new());
        out.push(format!("  {BANNER}"));
        out.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::case::CaseFront;
    use crate::model::situation::*;

    fn case(id: &str, stage: Stage, c: Constraint, outcome: OutcomeClass) -> CaseFront {
        CaseFront {
            id: id.to_string(),
            practice: format!("Did {id}."),
            asserted_by: "Test".to_string(),
            stage,
            binding_constraint: c,
            cash_position: CashPosition::NotStated,
            channel: Channel::NotStated,
            headcount: Headcount::NotStated,
            already_tried: Vec::new(),
            action_type: ActionType::SalesMechanic,
            supports_claims: Vec::new(),
            outcome_class: outcome,
            observed: "self_reported".to_string(),
            context: None,
            claimed_result: None,
            provenance: None,
        }
    }

    fn empty_graph() -> Graph {
        Graph {
            edges: Vec::new(),
            contested: std::collections::HashSet::new(),
        }
    }

    #[test]
    fn feeding_a_failed_case_its_own_situation_warns_and_the_totals_sum() {
        let base = CaseBase(vec![
            case("c1", Stage::PreRevenue, Constraint::Cash, OutcomeClass::Worked),
            case("c2", Stage::PreRevenue, Constraint::Demand, OutcomeClass::Failed),
            case("c3", Stage::Portfolio, Constraint::Cash, OutcomeClass::Worked),
        ]);
        let r = failures_baseline(&base, &empty_graph());
        assert_eq!(r.total, 1, "one failed case in the base");
        assert_eq!(r.rows.len(), r.total);
        assert_eq!(r.rows[0].case_id, "c2");
        assert!(r.rows[0].warned, "the stop layer did not fire");
        assert!(
            r.rows[0].counter_shown,
            "the fed case was not shown beside the action"
        );
        assert!(
            !r.rows[0].recommended_failed,
            "the action came from a failed case"
        );
        assert_eq!(r.warned, 1);
        assert!(r.recommended_failed <= r.total);
        assert!(r.render().contains(BANNER));
    }
}
