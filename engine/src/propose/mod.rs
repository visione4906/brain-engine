//! PROPOSE: name ONE action, in a sentence, with the counter-cases showing.
//!
//! Spec 7 and WHAT_IT_IS line 3. Hiding the split is the magic box, and a
//! thing that only describes, retrieves or warns has removed its own risk
//! of being wrong and removed the function with it.

use crate::assist::Assist;
use crate::graph::Graph;
use crate::matching::{match_cases, CaseBase, DiscardLog, Scored};
use crate::model::case::OutcomeClass;
use crate::model::situation::{opposes, Situation};
use crate::stop::{warnings, StopWarning};

/// A counter-case carries WHY it counters: it failed nearby, or it took
/// the stated opposite of the proposed action. The second kind became
/// possible on 2026-08-12 when actions were typed; before that the list
/// was outcome-based only.
#[derive(Debug, Clone)]
pub struct CounterCase {
    pub case: Scored,
    pub why: String,
}

#[derive(Debug, Clone)]
pub struct Proposal {
    pub action: String,             // ONE sentence, from the best case
    pub from_case: String,
    pub adaptation: Option<String>, // shown as a step, never silent
    pub counter: Vec<CounterCase>,  // failed nearby, or did the opposite
    pub cannot_settle: Option<String>,
    pub warnings: Vec<StopWarning>,
    pub expectation_material: Vec<(String, String)>,
    /// Candidate ids the model added. They are DISPLAYED and never ranked.
    pub via_model: Vec<String>,
    /// The full practice text of the case the action came from.
    pub from_case_full: String,
    pub from_case_outcome: Option<OutcomeClass>,
    pub from_case_observed: String,
}

/// The first sentence of a practice, which is the one action named.
fn one_sentence(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.find(". ") {
        Some(i) => flat[..=i].to_string(),
        None => flat,
    }
}

pub fn propose(
    s: &Situation,
    base: &CaseBase,
    g: &Graph,
    assist: &dyn Assist,
) -> (Proposal, DiscardLog) {
    // RANKING NEVER CONSULTS assist. This call is identical whether the
    // model is on or off, which is what the identity test proves.
    let (scored, log) = match_cases(s, base);

    // widen only ADDS ids for display, after the ranking exists
    let via_model: Vec<String> = assist
        .widen(s)
        .into_iter()
        .filter(|id| base.0.iter().any(|c| c.id == *id))
        .collect();

    let warns = warnings(s, base);

    let top = scored.first();
    // THE ACTION NEVER COMES FROM A CASE THAT FAILED. The best-scoring
    // survivor that did not fail names the action, and every failed case
    // that outranked it is shown beside the action in the counter list. If
    // every survivor failed, no action is named: pointing at something
    // known to have not worked is not a proposal.
    let chosen = scored.iter().find(|x| x.outcome != OutcomeClass::Failed);
    let (action, from_case, from_full, from_outcome, from_observed) = match chosen {
        Some(t) => {
            let full = base
                .0
                .iter()
                .find(|c| c.id == t.id)
                .map(|c| c.practice.clone())
                .unwrap_or_default();
            let observed = base
                .0
                .iter()
                .find(|c| c.id == t.id)
                .map(|c| c.observed.clone())
                .unwrap_or_default();
            (
                one_sentence(&t.practice),
                t.id.clone(),
                full,
                Some(t.outcome),
                observed,
            )
        }
        None if scored.is_empty() => (
            "THE CASE BASE HAS NOTHING COMPARABLE. No action is named.".to_string(),
            String::new(),
            String::new(),
            None,
            String::new(),
        ),
        None => (
            "EVERY COMPARABLE CASE FAILED. No action is named - the failed cases \
             are shown below."
                .to_string(),
            String::new(),
            String::new(),
            None,
            String::new(),
        ),
    };

    // counter-cases, two kinds, both within 80 percent of the top score OR
    // outranking the chosen case:
    //   FAILED survivors - so the failed self-match is shown beside the
    //   action, never silently skipped; and
    //   survivors that took the STATED OPPOSITE of the proposed action
    //   (situation_types.py OPPOSES) - a comparable operator went the
    //   other way, and what happened to them travels with the proposal.
    // an opposite that FAILED is already in the first kind; showing it
    // twice would count one fact twice.
    let chosen_type = chosen.and_then(|t| {
        base.0.iter().find(|c| c.id == t.id).map(|c| c.action_type)
    });
    let counter: Vec<CounterCase> = match top {
        Some(t) => scored
            .iter()
            .filter(|x| {
                x.score >= t.score * 0.8
                    || chosen.map(|c| x.score >= c.score).unwrap_or(true)
            })
            .filter_map(|x| {
                if x.outcome == OutcomeClass::Failed {
                    return Some(CounterCase {
                        case: x.clone(),
                        why: "failed in a comparable situation".to_string(),
                    });
                }
                if chosen.map(|c| c.id == x.id).unwrap_or(false) {
                    return None;
                }
                let xt = base.0.iter().find(|c| c.id == x.id)?.action_type;
                match chosen_type {
                    Some(ct) if opposes(ct, xt) => Some(CounterCase {
                        case: x.clone(),
                        why: format!(
                            "took the stated opposite ({}) and it {}",
                            xt.wire(),
                            match x.outcome {
                                OutcomeClass::Worked => "worked",
                                OutcomeClass::Mixed => "was mixed",
                                OutcomeClass::Failed => return None,
                            }
                        ),
                    }),
                    _ => None,
                }
            })
            .collect(),
        None => Vec::new(),
    };

    // cannot settle: the top two within 10 percent with OPPOSITE outcomes
    let cannot_settle = match (scored.first(), scored.get(1)) {
        (Some(a), Some(b))
            if b.score >= a.score * 0.9
                && a.outcome != b.outcome
                && matches!(
                    (a.outcome, b.outcome),
                    (OutcomeClass::Worked, OutcomeClass::Failed)
                        | (OutcomeClass::Failed, OutcomeClass::Worked)
                ) =>
        {
            let (w, f) = if a.outcome == OutcomeClass::Worked {
                (&a.id, &b.id)
            } else {
                (&b.id, &a.id)
            };
            Some(format!(
                "the case base cannot decide this: {w} worked and {f} failed in the same box"
            ))
        }
        _ => None,
    };

    let expectation_material: Vec<(String, String)> = scored
        .iter()
        .take(5)
        .filter_map(|x| {
            base.0.iter().find(|c| c.id == x.id).map(|c| {
                (
                    c.id.clone(),
                    c.claimed_result
                        .clone()
                        .unwrap_or_else(|| "(no claimed result recorded)".to_string()),
                )
            })
        })
        .collect();

    // the contested marks come from the graph and travel with the proposal.
    // they hang off the CHOSEN case - the one being acted on - not the top
    // of the ranking.
    let adaptation = chosen.and_then(|t| {
        let contested: Vec<&String> = base
            .0
            .iter()
            .find(|c| c.id == t.id)
            .map(|c| {
                c.supports_claims
                    .iter()
                    .filter(|id| g.contested.contains(*id))
                    .collect()
            })
            .unwrap_or_default();
        if contested.is_empty() {
            None
        } else {
            Some(format!(
                "the claims under this case are not all safe to stand on: {} \
                 {} contested in the grounded extension. read {} before acting.",
                contested.len(),
                if contested.len() == 1 { "claim is" } else { "claims are" },
                contested
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    });

    (
        Proposal {
            action,
            from_case,
            adaptation,
            counter,
            cannot_settle,
            warnings: warns,
            expectation_material,
            via_model,
            from_case_full: from_full,
            from_case_outcome: from_outcome,
            from_case_observed: from_observed,
        },
        log,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::{DraftRecord, NoAssist};
    use crate::model::case::CaseFront;
    use crate::model::situation::*;

    fn case(id: &str, stage: Stage, c: Constraint, outcome: OutcomeClass) -> CaseFront {
        case_typed(id, stage, c, outcome, ActionType::SalesMechanic)
    }

    fn case_typed(
        id: &str,
        stage: Stage,
        c: Constraint,
        outcome: OutcomeClass,
        action_type: ActionType,
    ) -> CaseFront {
        CaseFront {
            id: id.to_string(),
            practice: format!("Did {id} deliberately. A second sentence that is not the action."),
            asserted_by: "Test".to_string(),
            stage,
            binding_constraint: c,
            cash_position: CashPosition::NotStated,
            channel: Channel::NotStated,
            headcount: Headcount::NotStated,
            already_tried: Vec::new(),
            action_type,
            supports_claims: Vec::new(),
            outcome_class: outcome,
            observed: "self_reported".to_string(),
            context: None,
            claimed_result: Some(format!("what followed for {id}")),
            provenance: None,
        }
    }

    fn empty_graph() -> Graph {
        Graph {
            edges: Vec::new(),
            contested: std::collections::HashSet::new(),
        }
    }

    fn situation(stage: Stage, c: Constraint) -> Situation {
        Situation {
            stage,
            binding_constraint: c,
            cash_position: CashPosition::NotStated,
            channel: Channel::NotStated,
            headcount: Headcount::NotStated,
            already_tried: Vec::new(),
        }
    }

    /// A test-only Assist that returns ids ALREADY in the base. If widening
    /// with candidates the ranking already had changes any score, the model
    /// is reaching into the scoring path.
    struct WideningStub;
    impl Assist for WideningStub {
        fn draft(&self, raw: &str) -> DraftRecord {
            DraftRecord {
                text: format!("drafted: {raw}"),
                by: "stub",
            }
        }
        fn widen(&self, _s: &Situation) -> Vec<String> {
            vec!["w1".to_string(), "w2".to_string()]
        }
    }

    fn base() -> CaseBase {
        CaseBase(vec![
            case("w1", Stage::PreRevenue, Constraint::Cash, OutcomeClass::Worked),
            case("f1", Stage::PreRevenue, Constraint::Cash, OutcomeClass::Failed),
            case("w2", Stage::PreRevenue, Constraint::Demand, OutcomeClass::Worked),
        ])
    }

    #[test]
    fn the_action_is_one_sentence_from_the_best_case() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (p, _) = propose(&s, &base(), &empty_graph(), &NoAssist);
        assert!(!p.from_case.is_empty());
        assert!(p.action.ends_with('.'), "not one sentence: {}", p.action);
        assert!(!p.action.contains("second sentence"));
    }

    #[test]
    fn a_failed_case_at_the_same_stage_and_constraint_always_warns() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (p, _) = propose(&s, &base(), &empty_graph(), &NoAssist);
        assert!(
            p.warnings.iter().any(|w| w.case_id == "f1"),
            "f1 did not warn: {:?}",
            p.warnings
        );
    }

    #[test]
    fn the_warning_survives_the_failed_case_being_the_top_match() {
        // a base where the ONLY comparable case is the failed one: no
        // action is named, and BOTH display layers still show the case -
        // the stop warning (from the base) and the counter list (from the
        // ranking).
        let b = CaseBase(vec![case(
            "f1",
            Stage::PreRevenue,
            Constraint::Cash,
            OutcomeClass::Failed,
        )]);
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (p, _) = propose(&s, &b, &empty_graph(), &NoAssist);
        assert!(
            p.from_case.is_empty(),
            "a failed case must not name the action: {}",
            p.from_case
        );
        assert!(
            p.action.contains("EVERY COMPARABLE CASE FAILED"),
            "{}",
            p.action
        );
        assert!(p.warnings.iter().any(|w| w.case_id == "f1"));
        assert!(p.counter.iter().any(|c| c.case.id == "f1"));
    }

    #[test]
    fn the_action_comes_from_the_best_case_that_did_not_fail() {
        // f1 outranks w2 for this situation, two matched axes to one, and
        // f1 failed. the action must come from w2 with f1 shown beside it.
        let b = CaseBase(vec![
            case("f1", Stage::PreRevenue, Constraint::Cash, OutcomeClass::Failed),
            case("w2", Stage::PreRevenue, Constraint::Demand, OutcomeClass::Worked),
        ]);
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (p, _) = propose(&s, &b, &empty_graph(), &NoAssist);
        assert_eq!(p.from_case, "w2");
        assert_eq!(p.from_case_outcome, Some(OutcomeClass::Worked));
        assert!(
            p.counter.iter().any(|c| c.case.id == "f1"),
            "the failed case that outranked the action is hidden: {:?}",
            p.counter
        );
    }

    #[test]
    fn a_comparable_case_that_took_the_stated_opposite_is_shown() {
        // a1 (acquire) and d9 (divest) tie on both axes; a1 wins the tie
        // by id and names the action. d9 took the stated opposite and
        // WORKED - it must appear as a counter-case saying so. m5 is
        // comparable and worked but opposes nothing, so it must not.
        let b = CaseBase(vec![
            case_typed("a1", Stage::Portfolio, Constraint::None, OutcomeClass::Worked, ActionType::Acquire),
            case_typed("d9", Stage::Portfolio, Constraint::None, OutcomeClass::Worked, ActionType::Divest),
            case_typed("m5", Stage::Portfolio, Constraint::None, OutcomeClass::Worked, ActionType::Learn),
        ]);
        let s = situation(Stage::Portfolio, Constraint::None);
        let (p, _) = propose(&s, &b, &empty_graph(), &NoAssist);
        assert_eq!(p.from_case, "a1");
        let d9 = p
            .counter
            .iter()
            .find(|c| c.case.id == "d9")
            .expect("the opposite-action case is not shown");
        assert!(d9.why.contains("opposite") && d9.why.contains("divest"), "{}", d9.why);
        assert!(
            !p.counter.iter().any(|c| c.case.id == "m5"),
            "a non-opposed worked case is not a counter"
        );
        assert!(
            !p.counter.iter().any(|c| c.case.id == "a1"),
            "the chosen case cannot counter itself"
        );
    }

    #[test]
    fn opposite_outcomes_in_a_dead_heat_cannot_settle() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (p, _) = propose(&s, &base(), &empty_graph(), &NoAssist);
        let msg = p.cannot_settle.expect("w1 and f1 tie on both axes");
        assert!(msg.contains("w1") && msg.contains("f1"));
    }

    /// SPEC 10.1.5. If turning the model off changes how anything is ranked,
    /// the model was deciding, and that is a bug.
    #[test]
    fn the_model_cannot_change_a_single_score() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (off, log_off) = propose(&s, &base(), &empty_graph(), &NoAssist);
        let (on, log_on) = propose(&s, &base(), &empty_graph(), &WideningStub);

        assert_eq!(off.action, on.action);
        assert_eq!(off.from_case, on.from_case);
        assert_eq!(off.cannot_settle, on.cannot_settle);
        assert_eq!(off.warnings, on.warnings);
        assert_eq!(off.counter.len(), on.counter.len());
        for (a, b) in off.counter.iter().zip(on.counter.iter()) {
            assert_eq!(a.case.id, b.case.id);
            assert_eq!(a.case.score.to_bits(), b.case.score.to_bits());
            assert_eq!(a.why, b.why);
        }
        assert_eq!(log_off.weights.w, log_on.weights.w);
        assert_eq!(log_off.zero_overlap, log_on.zero_overlap);

        // and the only difference is the labelled, display-only addition
        assert!(off.via_model.is_empty());
        assert_eq!(on.via_model, vec!["w1".to_string(), "w2".to_string()]);
    }

    #[test]
    fn draft_is_labelled_and_never_decides() {
        let d = WideningStub.draft("a note");
        assert_eq!(d.by, "stub");
        assert!(d.text.contains("a note"));
        let n = NoAssist.draft("a note");
        assert_eq!(n.by, "none");
        assert_eq!(n.text, "a note");
    }
}
