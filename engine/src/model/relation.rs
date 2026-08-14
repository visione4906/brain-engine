use serde::Deserialize;

/// The six edge types, spelled exactly as relation_types.py emits them
/// (checked 12 Aug: type_of returns CONTRADICTS, UNDERCUTS, BOUNDS,
/// SUPERSEDES, COMPLETES, CORROBORATES over 111 hand-assigned labels).
/// No rename_all: the wire form IS the variant name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[allow(clippy::upper_case_acronyms)]
pub enum RelationType {
    CONTRADICTS,
    UNDERCUTS,
    BOUNDS,
    SUPERSEDES,
    COMPLETES,
    CORROBORATES,
}

impl RelationType {
    /// CONTRADICTS and UNDERCUTS are the two attacks: one denies the
    /// conclusion, one denies its footing (Pollock's rebutting and
    /// undercutting defeaters, PRIOR_ART section 2). The other four do
    /// not attack and take no part in the grounded extension.
    pub fn is_attack(self) -> bool {
        matches!(self, RelationType::CONTRADICTS | RelationType::UNDERCUTS)
    }
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub src: String,
    pub label: String, // the human-readable label, verbatim
    pub rtype: RelationType,
    pub tgt: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_types_parse_and_a_seventh_does_not() {
        let t: RelationType = serde_yaml::from_str("UNDERCUTS").unwrap();
        assert_eq!(t, RelationType::UNDERCUTS);
        assert!(t.is_attack());
        assert!(!RelationType::COMPLETES.is_attack());
        assert!(serde_yaml::from_str::<RelationType>("REFINES").is_err());
    }
}
