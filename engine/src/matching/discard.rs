//! The discard log.
//!
//! Spec 10.1.1: you cannot receive matches without receiving the discards.
//! Not a println. A print can be forgotten, commented out or lost in a pipe,
//! WHICH IS EXACTLY HOW THE YIELD TABLE GOT WRITTEN. A signature cannot be
//! forgotten. The rule becomes the type.

/// The weights the six axes were scored with, and the paragraph saying what
/// they are and what they are a proxy for. The derivation travels WITH the
/// numbers so no output can quote a weight without saying where it came from.
#[derive(Debug, Clone)]
pub struct AxisWeights {
    pub w: [f64; 6],
    pub derivation: String,
}

/// The names of the six axes, in the order `AxisWeights.w` uses.
pub const AXIS_NAMES: [&str; 6] = [
    "stage",
    "binding_constraint",
    "cash_position",
    "channel",
    "headcount",
    "already_tried",
];

#[derive(Debug, Clone)]
pub struct DiscardLog {
    pub considered: usize,
    /// (case_id, reason). Populated by the hard-incompatibility rule table
    /// in score.rs - one rule since 2026-08-12 (the personal boundary), and
    /// the bar for adding more is written above the table. The count of
    /// rules prints even when it is zero, so an empty section can never
    /// read as "nothing was incompatible".
    pub hard_dropped: Vec<(String, String)>,
    pub zero_overlap: Vec<String>,
    pub not_stated_by_axis: [usize; 6],
    pub weights: AxisWeights,
    /// How many hard-incompatibility rules exist at all.
    pub hard_rules_defined: usize,
}

impl DiscardLog {
    /// Every count carries its denominator and every filter says what it
    /// discarded. This repository has 31 catalogued failures of that rule.
    pub fn render(&self) -> String {
        let n = self.considered;
        let mut out = vec![format!("  DISCARD LOG, denominator {n} cases considered")];
        out.push(format!(
            "    hard-incompatibility rules: {} defined, {} of {n} cases dropped by them",
            self.hard_rules_defined,
            self.hard_dropped.len()
        ));
        for (id, why) in &self.hard_dropped {
            out.push(format!("      {id}: {why}"));
        }
        out.push(format!(
            "    zero stated-axis overlap: {} of {n} cases, so they never scored",
            self.zero_overlap.len()
        ));
        if !self.zero_overlap.is_empty() {
            out.push(format!("      {}", self.zero_overlap.join(", ")));
        }
        out.push(format!("    not_stated in the case base, per axis, out of {n}:"));
        for (i, name) in AXIS_NAMES.iter().enumerate() {
            out.push(format!(
                "      {name:<22} {:>3} of {n}",
                self.not_stated_by_axis[i]
            ));
        }
        out.push("    axis weights, and what they are:".to_string());
        for (i, name) in AXIS_NAMES.iter().enumerate() {
            out.push(format!("      {name:<22} {:.4}", self.weights.w[i]));
        }
        for line in self.weights.derivation.lines() {
            out.push(format!("      {line}"));
        }
        out.join("\n")
    }
}
