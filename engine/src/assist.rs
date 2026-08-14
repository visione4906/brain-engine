//! The model, behind a trait, unable to decide anything.
//!
//! Spec 10.1.5, verbatim: disabled, the brain still matches, proposes,
//! expects and scores - narrower candidates, manual entry, SAME ANSWER
//! COMPUTED THE SAME WAY. IF TURNING THE MODEL OFF CHANGES HOW ANYTHING IS
//! RANKED, THE MODEL WAS DECIDING, AND THAT IS A BUG.
//!
//! `widen` ADDS candidates and cannot remove or reorder one. `draft` writes
//! words a human confirms and never writes to a case file.

use crate::model::situation::Situation;

pub struct DraftRecord {
    pub text: String,
    pub by: &'static str,
}

pub trait Assist {
    fn draft(&self, raw: &str) -> DraftRecord; // a human confirms
    fn widen(&self, s: &Situation) -> Vec<String>; // adds candidates only
}

pub struct NoAssist;

impl Assist for NoAssist {
    fn draft(&self, raw: &str) -> DraftRecord {
        DraftRecord {
            text: raw.to_string(),
            by: "none",
        }
    }
    fn widen(&self, _s: &Situation) -> Vec<String> {
        Vec::new()
    }
}
