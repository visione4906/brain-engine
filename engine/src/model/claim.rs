use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct ClaimFront {
    pub id: String,
    pub claim: String,
    pub domain: String,
    #[serde(default)]
    pub rank: Option<String>,
    pub asserted_by: String,
    #[serde(default)]
    pub internal_validity: Option<String>,
    #[serde(default)]
    pub evidence_tier: Option<String>,
    #[serde(default)]
    pub evidence_status: Option<String>,
    #[serde(default)]
    pub provenance: Option<String>,
}
