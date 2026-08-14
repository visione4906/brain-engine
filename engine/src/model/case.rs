use super::situation::{
    ActionType, AlreadyTried, CashPosition, Channel, Constraint, Headcount, Stage,
};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeClass {
    Worked,
    Failed,
    Mixed,
}

/// Unknown extra keys are ALLOWED (front matter varies per record);
/// unknown ENUM VALUES are refused. That split is deliberate: spec
/// 10.1.2 is about axes, and denying unknown fields would make every
/// annotation comment a load failure.
#[derive(Debug, Clone, Deserialize)]
pub struct CaseFront {
    pub id: String,
    pub practice: String,
    pub asserted_by: String,
    pub stage: Stage,
    pub binding_constraint: Constraint,
    // The four axes added 2026-08-12 carry NO serde default on purpose.
    // After the back-fill an absent axis is a load error, because a silent
    // default is the failure mode this repository catalogues: a record that
    // never said anything and a record that said not_stated would become
    // the same record, and only one of them is honest.
    pub cash_position: CashPosition,
    pub channel: Channel,
    pub headcount: Headcount,
    /// An EMPTY list is this axis's not_stated. `nothing` is the stronger
    /// statement that the source called this the opening move.
    pub already_tried: Vec<AlreadyTried>,
    /// NOT an axis and never scored. No default for the same reason as the
    /// axes above - and no not_stated at all: a practice IS an action.
    pub action_type: ActionType,
    #[serde(default)]
    pub supports_claims: Vec<String>,
    pub outcome_class: OutcomeClass,
    pub observed: String,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub claimed_result: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The YAML below is the shape act-0001 actually carries, checked
    /// against the file on 12 Aug, plus the two keys (record_type,
    /// evidence_status) that no struct field claims - they must be
    /// tolerated, not refused.
    #[test]
    fn case_front_parses_real_shape() {
        let y = r#"
id: act-0001
practice: pre-sold each location
asserted_by: Test Person
stage: multi_unit
binding_constraint: cash
cash_position: funded_by_cashflow
channel: paid_ads
headcount: not_stated
already_tried: []
action_type: sell_first
supports_claims: [ops-0011, fin-0001]
outcome_class: worked
observed: self_reported
evidence_status: self_reported_unaudited
record_type: spoken_self_description
"#;
        let c: CaseFront = serde_yaml::from_str(y).unwrap();
        assert_eq!(c.id, "act-0001");
        assert_eq!(c.outcome_class, OutcomeClass::Worked);
        assert_eq!(c.supports_claims.len(), 2);
        let bad = y.replace("multi_unit", "hypergrowth");
        let err = serde_yaml::from_str::<CaseFront>(&bad).unwrap_err().to_string();
        assert!(err.contains("hypergrowth"), "error did not name the value: {err}");
    }

    /// After the back-fill, silence on a new axis is a load failure. This is
    /// the test that keeps it that way.
    #[test]
    fn a_missing_new_axis_refuses_to_load() {
        let y = r#"
id: act-9999
practice: does a thing
asserted_by: Nobody
stage: personal
binding_constraint: cash
channel: not_stated
headcount: solo
already_tried: []
outcome_class: worked
observed: self_reported
"#;
        let err = serde_yaml::from_str::<CaseFront>(y).unwrap_err().to_string();
        assert!(
            err.contains("cash_position"),
            "error did not name the absent axis: {err}"
        );
    }
}
