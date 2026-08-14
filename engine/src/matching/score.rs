//! Scoring, and the weights that drive it.
//!
//! WEIGHTS ARE MEASURED, NOT GUESSED (spec 6.2), and since 2026-08-12 the
//! target is the one the spec asked for: each axis is weighted by how the
//! ACTION TYPE splits across its values, now that the 66 actions carry a
//! read-off type. AxisWeights.derivation still carries the caveat that
//! matters into every output - 29 action values over 66 cases is a small
//! sample and the estimate is weak - so no weight can be quoted without
//! that being quoted with it.

use super::discard::{AxisWeights, DiscardLog, AXIS_NAMES};
use crate::model::case::{CaseFront, OutcomeClass};
use crate::model::situation::{
    ActionType, AlreadyTried, CashPosition, Channel, Constraint, Headcount, Situation, Stage,
};
use std::collections::HashMap;

pub struct CaseBase(pub Vec<CaseFront>);

#[derive(Debug, Clone)]
pub struct Scored {
    pub id: String,
    pub score: f64,
    pub matched_axes: u8,
    pub outcome: OutcomeClass,
    pub practice: String,
}

/// The floor. An axis whose outcomes do not split at all still counts for
/// something when it agrees, because "this axis discriminates nothing in a
/// base of this size" is a statement about 66 cases, not about the world.
const FLOOR: f64 = 0.05;

const DERIVATION: &str = "\
these weights are MEASURED off the case base, not chosen. each axis is
scored by the normalized mutual information between its value and the
case's ACTION TYPE, MI / sqrt(H(axis) * H(action)), over the cases that
state that axis; not_stated is excluded from both sides. the six are then
normalized to sum to 1, floored at 0.05 each, and renormalized.
THIS IS THE TARGET THE SPEC ASKED FOR - an axis matters to the extent it
predicts WHAT comparable operators did - and it became measurable on
2026-08-12 when the 66 actions were typed by reading (29 types,
situation_types.py). before that date the target was outcome_class and
outputs from then carry that older derivation text.
AND IT IS STILL A WEAK PROXY FOR THE TRUTH. mutual information between
29 action values and a handful of axis values, over 66 cases most of
which say not_stated on most axes, is a small-sample estimate biased
upward. it is used because it is measured and stated, not because it is
precise.";

/// The value of an axis for one case, as a string, or None when the case
/// does not state it. already_tried joins its (sorted) set, and an empty
/// list is that axis's not_stated.
fn axis_value(c: &CaseFront, axis: usize) -> Option<String> {
    let v = match axis {
        0 => c.stage.wire().to_string(),
        1 => {
            if c.binding_constraint == Constraint::NotStated {
                return None;
            }
            c.binding_constraint.wire().to_string()
        }
        2 => {
            if c.cash_position == CashPosition::NotStated {
                return None;
            }
            c.cash_position.wire().to_string()
        }
        3 => {
            if c.channel == Channel::NotStated {
                return None;
            }
            c.channel.wire().to_string()
        }
        4 => {
            if c.headcount == Headcount::NotStated {
                return None;
            }
            c.headcount.wire().to_string()
        }
        5 => {
            if c.already_tried.is_empty() {
                return None;
            }
            let mut names: Vec<&str> = c.already_tried.iter().map(|t| t.wire()).collect();
            names.sort_unstable();
            names.join("+")
        }
        _ => unreachable!("six axes"),
    };
    Some(v)
}

fn entropy(counts: &[usize]) -> f64 {
    let n: usize = counts.iter().sum();
    if n == 0 {
        return 0.0;
    }
    counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = *c as f64 / n as f64;
            -p * p.log2()
        })
        .sum()
}

/// Normalized mutual information between one axis and the ACTION TYPE,
/// over the cases that state the axis. The action is what the weight has
/// to predict for retrieval to be useful: which move comparable operators
/// made, not how it went for them.
fn nmi(base: &CaseBase, axis: usize) -> f64 {
    let pairs: Vec<(String, &'static str)> = base
        .0
        .iter()
        .filter_map(|c| axis_value(c, axis).map(|v| (v, c.action_type.wire())))
        .collect();
    let n = pairs.len();
    if n == 0 {
        return 0.0;
    }
    let mut ax: HashMap<&str, usize> = HashMap::new();
    let mut oc: HashMap<&str, usize> = HashMap::new();
    let mut joint: HashMap<(&str, &str), usize> = HashMap::new();
    for (v, o) in &pairs {
        *ax.entry(v.as_str()).or_insert(0) += 1;
        *oc.entry(*o).or_insert(0) += 1;
        *joint.entry((v.as_str(), *o)).or_insert(0) += 1;
    }
    let h_a = entropy(&ax.values().copied().collect::<Vec<_>>());
    let h_o = entropy(&oc.values().copied().collect::<Vec<_>>());
    if h_a <= 0.0 || h_o <= 0.0 {
        return 0.0;
    }
    let nf = n as f64;
    let mut mi = 0.0;
    for ((a, o), c) in &joint {
        let p_ao = *c as f64 / nf;
        let p_a = ax[a] as f64 / nf;
        let p_o = oc[o] as f64 / nf;
        mi += p_ao * (p_ao / (p_a * p_o)).log2();
    }
    (mi / (h_a * h_o).sqrt()).max(0.0)
}

pub fn axis_weights(base: &CaseBase) -> AxisWeights {
    let raw: Vec<f64> = (0..6).map(|a| nmi(base, a)).collect();
    let sum: f64 = raw.iter().sum();
    let mut w = [0.0f64; 6];
    for i in 0..6 {
        w[i] = if sum > 0.0 { raw[i] / sum } else { 1.0 / 6.0 };
        if w[i] < FLOOR {
            w[i] = FLOOR;
        }
    }
    let total: f64 = w.iter().sum();
    for v in w.iter_mut() {
        *v /= total;
    }
    AxisWeights {
        w,
        derivation: DERIVATION.to_string(),
    }
}

/// The hard-incompatibility rule table. ONE rule as of 2026-08-12, and
/// THE BAR FOR ADDING ANOTHER IS WRITTEN HERE: a rule must follow from
/// the vocabulary's own definitions - the case is a different KIND of
/// record for this situation - never from a judgment that the match is
/// weak. Weak matches are what scoring is for, and a judgment hidden in
/// a discard is a match nobody gets to see. The log names every case a
/// rule drops, so a case that WOULD have transferred is visible in the
/// discard log rather than silently gone.
///
/// RULE 1, THE PERSONAL BOUNDARY. STAGES defines `personal` as "a
/// personal practice, not an action taken on a business". A situation at
/// a business stage asking what comparable operators did cannot receive
/// a record the vocabulary itself says is not a business action - and a
/// personal situation cannot receive a business case, for the same
/// reason in reverse.
fn hard_incompatible(s: &Situation, c: &CaseFront) -> Option<String> {
    match (s.stage == Stage::Personal, c.stage == Stage::Personal) {
        (false, true) => Some(
            "the personal boundary: a personal practice is not an action \
             taken on a business (STAGES), and this situation is at a \
             business stage"
                .to_string(),
        ),
        (true, false) => Some(
            "the personal boundary: this situation is personal, and the \
             case is an action taken on a business (STAGES)"
                .to_string(),
        ),
        _ => None,
    }
}
const HARD_RULES_DEFINED: usize = 1;

/// The situation's value on an axis, or None when the situation is silent.
fn situation_value(s: &Situation, axis: usize) -> Option<String> {
    let v = match axis {
        0 => s.stage.wire().to_string(),
        1 => {
            if s.binding_constraint == Constraint::NotStated {
                return None;
            }
            s.binding_constraint.wire().to_string()
        }
        2 => {
            if s.cash_position == CashPosition::NotStated {
                return None;
            }
            s.cash_position.wire().to_string()
        }
        3 => {
            if s.channel == Channel::NotStated {
                return None;
            }
            s.channel.wire().to_string()
        }
        4 => {
            if s.headcount == Headcount::NotStated {
                return None;
            }
            s.headcount.wire().to_string()
        }
        5 => {
            if s.already_tried.is_empty() {
                return None;
            }
            "list".to_string()
        }
        _ => unreachable!("six axes"),
    };
    Some(v)
}

fn jaccard(a: &[AlreadyTried], b: &[AlreadyTried]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.iter().filter(|x| b.contains(x)).count() as f64;
    let union = a.len() + b.iter().filter(|x| !a.contains(x)).count();
    if union == 0 {
        0.0
    } else {
        inter / union as f64
    }
}

pub fn match_cases(s: &Situation, base: &CaseBase) -> (Vec<Scored>, DiscardLog) {
    let weights = axis_weights(base);
    let mut scored = Vec::new();
    let mut hard_dropped = Vec::new();
    let mut zero_overlap = Vec::new();
    let mut not_stated_by_axis = [0usize; 6];

    for c in &base.0 {
        for axis in 0..6 {
            if axis_value(c, axis).is_none() {
                not_stated_by_axis[axis] += 1;
            }
        }
        if let Some(why) = hard_incompatible(s, c) {
            hard_dropped.push((c.id.clone(), why));
            continue;
        }
        let mut score = 0.0;
        let mut matched = 0u8;
        for axis in 0..5 {
            let (sv, cv) = (situation_value(s, axis), axis_value(c, axis));
            if let (Some(a), Some(b)) = (sv, cv) {
                if a == b {
                    score += weights.w[axis];
                    matched += 1;
                }
            }
        }
        let j = jaccard(&s.already_tried, &c.already_tried);
        if j > 0.0 {
            score += weights.w[5] * j;
            matched += 1;
        }
        if matched == 0 {
            zero_overlap.push(c.id.clone());
            continue;
        }
        scored.push(Scored {
            id: c.id.clone(),
            score,
            matched_axes: matched,
            outcome: c.outcome_class,
            practice: c.practice.clone(),
        });
    }

    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });

    let log = DiscardLog {
        considered: base.0.len(),
        hard_dropped,
        zero_overlap,
        not_stated_by_axis,
        weights,
        hard_rules_defined: HARD_RULES_DEFINED,
    };
    (scored, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(
        id: &str,
        stage: Stage,
        c: Constraint,
        outcome: OutcomeClass,
    ) -> CaseFront {
        CaseFront {
            id: id.to_string(),
            practice: format!("the practice of {id}"),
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

    fn mini_base() -> CaseBase {
        CaseBase(vec![
            case("c1", Stage::PreRevenue, Constraint::Cash, OutcomeClass::Worked),
            case("c2", Stage::PreRevenue, Constraint::Demand, OutcomeClass::Failed),
            case("c3", Stage::Portfolio, Constraint::Cash, OutcomeClass::Worked),
        ])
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

    #[test]
    fn discards_arrive_with_the_matches_and_sum_to_considered() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (scored, log) = match_cases(&s, &mini_base());
        assert_eq!(log.considered, 3);
        assert_eq!(
            scored.len() + log.hard_dropped.len() + log.zero_overlap.len(),
            3
        );
    }

    #[test]
    fn same_stage_and_constraint_outranks_stage_only() {
        let s = situation(Stage::PreRevenue, Constraint::Cash);
        let (scored, _) = match_cases(&s, &mini_base());
        assert_eq!(scored[0].id, "c1");
        assert_eq!(scored[0].matched_axes, 2);
    }

    #[test]
    fn not_stated_contributes_nothing_either_direction() {
        let mut s = situation(Stage::PreRevenue, Constraint::NotStated);
        let (a, _) = match_cases(&s, &mini_base());
        s.binding_constraint = Constraint::Cash;
        let (b, _) = match_cases(&s, &mini_base());
        let sc = |v: &[Scored], id: &str| v.iter().find(|x| x.id == id).unwrap().score;
        assert!(sc(&b, "c1") >= sc(&a, "c1"));
    }

    #[test]
    fn a_case_agreeing_on_no_stated_axis_is_discarded_not_scored() {
        // portfolio + demand: c3 shares the stage, c2 shares the constraint,
        // and c1 (pre_revenue + cash) shares NEITHER, so only c1 is dropped.
        let s = situation(Stage::Portfolio, Constraint::Demand);
        let (scored, log) = match_cases(&s, &mini_base());
        assert_eq!(log.zero_overlap, vec!["c1".to_string()]);
        assert_eq!(scored.len(), 2);
        let ids: Vec<&str> = scored.iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains(&"c2") && ids.contains(&"c3"));
        for s in &scored {
            assert_eq!(s.matched_axes, 1);
        }
    }

    #[test]
    fn the_personal_boundary_drops_cases_in_both_directions() {
        // STAGES defines `personal` as "a personal practice, not an action
        // taken on a business" - so across that boundary a case is a
        // different KIND of record, not a weak match. Both directions, and
        // the log names what was dropped and why.
        let b = CaseBase(vec![
            case("biz", Stage::OwnerOperator, Constraint::Cash, OutcomeClass::Worked),
            case("per", Stage::Personal, Constraint::Cash, OutcomeClass::Worked),
        ]);
        let s = situation(Stage::OwnerOperator, Constraint::Cash);
        let (scored, log) = match_cases(&s, &b);
        assert_eq!(log.hard_dropped.len(), 1, "{:?}", log.hard_dropped);
        assert_eq!(log.hard_dropped[0].0, "per");
        assert!(log.hard_dropped[0].1.contains("personal"));
        assert!(scored.iter().any(|x| x.id == "biz"));
        assert!(!scored.iter().any(|x| x.id == "per"));

        let sp = situation(Stage::Personal, Constraint::Cash);
        let (scored, log) = match_cases(&sp, &b);
        assert_eq!(log.hard_dropped.len(), 1, "{:?}", log.hard_dropped);
        assert_eq!(log.hard_dropped[0].0, "biz");
        assert!(scored.iter().any(|x| x.id == "per"));
        assert!(!scored.iter().any(|x| x.id == "biz"));
    }

    #[test]
    fn the_rule_count_prints_and_the_sums_still_hold() {
        let b = CaseBase(vec![
            case("biz", Stage::OwnerOperator, Constraint::Cash, OutcomeClass::Worked),
            case("per", Stage::Personal, Constraint::Cash, OutcomeClass::Worked),
        ]);
        let s = situation(Stage::OwnerOperator, Constraint::Cash);
        let (scored, log) = match_cases(&s, &b);
        assert_eq!(log.hard_rules_defined, 1);
        assert!(log.render().contains("1 defined"));
        assert_eq!(
            scored.len() + log.hard_dropped.len() + log.zero_overlap.len(),
            log.considered
        );
    }

    #[test]
    fn every_weight_is_positive_and_they_sum_to_one() {
        let w = axis_weights(&mini_base());
        let total: f64 = w.w.iter().sum();
        assert!((total - 1.0).abs() < 1e-9, "weights summed to {total}");
        for (i, v) in w.w.iter().enumerate() {
            assert!(*v > 0.0, "{} weighted zero", AXIS_NAMES[i]);
        }
        // the derivation must admit what it is; the file writes it in capitals
        assert!(w.derivation.to_lowercase().contains("proxy"));
    }
}
