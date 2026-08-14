//! The six axes a situation is described on.
//!
//! The values are copied VERBATIM from situation_types.py. That file is the
//! one vocabulary home and it is an untouchable instrument; these enums are
//! its Rust half, and check::vocab_parity is what stops the two drifting.
//!
//! WHY A MACRO RATHER THAN SIX HAND-WRITTEN COPIES. Each axis needs the
//! enum, the wire name of every variant, and a list of all of them for the
//! parity check. Written three times per axis that is three places one
//! value can be added to two of. The macro takes ONE list per axis and
//! generates all three from it, so the three cannot disagree - and the
//! round-trip test below proves the generated wire name is the same string
//! serde actually reads and writes.

use serde::{Deserialize, Serialize};

macro_rules! vocab {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            /// Every variant, in vocabulary order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The wire name: the exact key situation_types.py uses.
            pub fn wire(self) -> &'static str {
                match self {
                    $($name::$variant => $wire),+
                }
            }

            /// The vocabulary as strings, for check::vocab_parity.
            pub fn all() -> Vec<&'static str> {
                Self::ALL.iter().map(|v| v.wire()).collect()
            }
        }
    };
}

vocab! {
    /// Where the operator was when they did it.
    Stage {
        PreRevenue => "pre_revenue",
        OwnerOperator => "owner_operator",
        HasTeam => "has_team",
        MultiUnit => "multi_unit",
        Portfolio => "portfolio",
        AdvisingOthers => "advising_others",
        Exiting => "exiting",
        Personal => "personal",
    }
}

vocab! {
    /// What was actually scarce. `none` and `window` were read off the
    /// failed cases on 2026-08-12: a stated absence ("none binding - a
    /// choice, not a forced move") is not silence, and a closing window
    /// ("there would not be time to enter them later") is not the
    /// operator's own hours.
    Constraint {
        Cash => "cash",
        Demand => "demand",
        Labour => "labour",
        Time => "time",
        Attention => "attention",
        Skill => "skill",
        None => "none",
        Window => "window",
        NotStated => "not_stated",
    }
}

vocab! {
    /// Where the money came from and whether it was the thing that bound.
    /// capital_surplus was NOT in the shape this task expected and the
    /// corpus insisted on it: six records state money was available and
    /// was not the limit.
    CashPosition {
        Constrained => "constrained",
        FundedByCashflow => "funded_by_cashflow",
        ExternalCapital => "external_capital",
        CapitalSurplus => "capital_surplus",
        NotStated => "not_stated",
    }
}

vocab! {
    /// How the operator reached the other side of the transaction. There is
    /// no `retail` here: it was expected before the reading and no record
    /// states it.
    Channel {
        PaidAds => "paid_ads",
        Content => "content",
        Outbound => "outbound",
        Referral => "referral",
        Platform => "platform",
        NotStated => "not_stated",
    }
}

vocab! {
    /// How many people were doing the work.
    Headcount {
        Solo => "solo",
        SmallTeam => "small_team",
        LayeredOrg => "layered_org",
        NotStated => "not_stated",
    }
}

vocab! {
    /// What had already been attempted, relative to this action. This axis
    /// is a LIST and has no not_stated value: an EMPTY list is silence, and
    /// `nothing` is the stronger statement that this was the opening move.
    AlreadyTried {
        Nothing => "nothing",
        ThisSameAction => "this_same_action",
        AWeakerVersion => "a_weaker_version",
        ADifferentApproach => "a_different_approach",
    }
}

vocab! {
    /// What kind of move the practice is. NOT a situation axis - a
    /// situation is the question and the action is the answer, so this
    /// lives on the case and the matcher never scores it. It drives
    /// direction-based counter-cases and the axis-weight target. Read off
    /// the 66 practice statements 2026-08-12, one value per record, and
    /// deliberately NO not_stated: a practice IS an action, so an
    /// untypeable record should fail to load rather than sit silent.
    ActionType {
        SellFirst => "sell_first",
        DoItYourself => "do_it_yourself",
        ChangeOffer => "change_offer",
        Decline => "decline",
        Omit => "omit",
        Concentrate => "concentrate",
        Invest => "invest",
        Acquire => "acquire",
        Divest => "divest",
        SelfFund => "self_fund",
        StaffUp => "staff_up",
        HireMethod => "hire_method",
        RemoveSelf => "remove_self",
        Redeploy => "redeploy",
        Learn => "learn",
        SequenceChanges => "sequence_changes",
        TestFirst => "test_first",
        Instrument => "instrument",
        Allocate => "allocate",
        PriceUp => "price_up",
        PriceDown => "price_down",
        SpendUp => "spend_up",
        SalesMechanic => "sales_mechanic",
        PublishCadence => "publish_cadence",
        VolumeOutreach => "volume_outreach",
        DoUnscalable => "do_unscalable",
        ProxyShortcut => "proxy_shortcut",
        SkipSafeguard => "skip_safeguard",
        PersonalRegimen => "personal_regimen",
    }
}

/// Pairs the corpus states BOTH sides of, copied VERBATIM from
/// situation_types.py's OPPOSES - check::opposes_parity stops them
/// drifting. A pair nobody stated both sides of is absent on purpose.
pub const OPPOSES: &[(ActionType, ActionType)] = &[
    (ActionType::PriceUp, ActionType::PriceDown),
    (ActionType::Acquire, ActionType::Divest),
    (ActionType::Acquire, ActionType::Decline),
    (ActionType::Acquire, ActionType::Omit),
    (ActionType::Invest, ActionType::Divest),
    (ActionType::StaffUp, ActionType::DoItYourself),
    (ActionType::DoItYourself, ActionType::RemoveSelf),
    (ActionType::VolumeOutreach, ActionType::DoUnscalable),
];

/// Whether two action types are stated opposites, in either order.
pub fn opposes(a: ActionType, b: ActionType) -> bool {
    OPPOSES
        .iter()
        .any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
}

#[derive(Debug, Clone)]
pub struct Situation {
    pub stage: Stage,
    pub binding_constraint: Constraint,
    pub cash_position: CashPosition,
    pub channel: Channel,
    pub headcount: Headcount,
    pub already_tried: Vec<AlreadyTried>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values_parse_and_unknown_raises() {
        let s: Stage = serde_yaml::from_str("multi_unit").unwrap();
        assert_eq!(s, Stage::MultiUnit);
        let c: Constraint = serde_yaml::from_str("not_stated").unwrap();
        assert_eq!(c, Constraint::NotStated);
        assert!(serde_yaml::from_str::<Stage>("scale_up").is_err());
        let p: CashPosition = serde_yaml::from_str("capital_surplus").unwrap();
        assert_eq!(p, CashPosition::CapitalSurplus);
        assert!(serde_yaml::from_str::<Channel>("retail").is_err());
        let t: Vec<AlreadyTried> = serde_yaml::from_str("[nothing, a_weaker_version]").unwrap();
        assert_eq!(t.len(), 2);
    }

    /// The wire name in `all()` must be the string serde itself reads and
    /// writes. If rename_all and the macro's literal ever disagree, the
    /// parity check would compare Rust against Rust and pass while the
    /// files failed to load.
    #[test]
    fn every_wire_name_round_trips_through_serde() {
        macro_rules! check {
            ($ty:ty) => {
                for v in <$ty>::ALL {
                    let name = v.wire();
                    let back: $ty = serde_yaml::from_str(name)
                        .unwrap_or_else(|e| panic!("{} did not parse: {e}", name));
                    assert_eq!(back, *v, "{} parsed to the wrong variant", name);
                }
                assert_eq!(<$ty>::all().len(), <$ty>::ALL.len());
            };
        }
        check!(Stage);
        check!(Constraint);
        check!(CashPosition);
        check!(Channel);
        check!(Headcount);
        check!(AlreadyTried);
        check!(ActionType);
    }

    #[test]
    fn opposition_is_symmetric_and_never_reflexive() {
        for (a, b) in OPPOSES {
            assert!(opposes(*a, *b) && opposes(*b, *a));
            assert_ne!(a, b, "{} opposes itself", a.wire());
        }
        assert!(!opposes(ActionType::Learn, ActionType::Learn));
        assert!(!opposes(ActionType::PriceUp, ActionType::Acquire));
    }
}
