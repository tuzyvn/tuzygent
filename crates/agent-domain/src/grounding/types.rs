use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Verified reference item stored in an authoritative catalog or evidence registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_year: Option<i32>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
}

impl EvidenceItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            source_uri: None,
            published_year: None,
            metadata: BTreeMap::new(),
        }
    }

    pub fn with_source_uri(mut self, uri: impl Into<String>) -> Self {
        self.source_uri = Some(uri.into());
        self
    }

    pub fn with_published_year(mut self, year: i32) -> Self {
        self.published_year = Some(year);
        self
    }

    pub fn with_metadata(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), val.into());
        self
    }
}

/// Unverified candidate citation/evidence request emitted during discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateReference {
    pub requested_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_hint: Option<i32>,
}

impl CandidateReference {
    pub fn new(requested_title: impl Into<String>) -> Self {
        Self {
            requested_title: requested_title.into(),
            proposed_id: None,
            year_hint: None,
        }
    }

    pub fn with_proposed_id(mut self, id: impl Into<String>) -> Self {
        self.proposed_id = Some(id.into());
        self
    }

    pub fn with_year_hint(mut self, year: i32) -> Self {
        self.year_hint = Some(year);
        self
    }
}

fn default_min_similarity() -> f64 {
    0.80
}

/// Policy for verifying candidate references against an authoritative catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationMatchPolicy {
    #[serde(default = "default_min_similarity")]
    pub min_title_similarity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_published_year: Option<i32>,
}

impl Default for VerificationMatchPolicy {
    fn default() -> Self {
        Self {
            min_title_similarity: default_min_similarity(),
            max_published_year: None,
        }
    }
}

/// Verified entry recorded inside `EvidenceRegistry`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifiedEvidenceEntry {
    pub item: EvidenceItem,
    pub similarity: f64,
    pub matched_from: String,
}

/// Rejected candidate reference with diagnostic reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RejectedCandidate {
    pub requested_title: String,
    pub reason: String,
    pub best_similarity: f64,
}

fn default_min_coverage() -> f64 {
    0.80
}

/// Policy enforcing anti-hallucination and minimum grounding coverage on generated artifacts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroundingPolicy {
    #[serde(default = "default_min_coverage")]
    pub min_coverage_ratio: f64,
    #[serde(default)]
    pub max_unverified_refs: usize,
    #[serde(default)]
    pub require_non_empty_registry: bool,
}

impl Default for GroundingPolicy {
    fn default() -> Self {
        Self {
            min_coverage_ratio: default_min_coverage(),
            max_unverified_refs: 0,
            require_non_empty_registry: false,
        }
    }
}

impl GroundingPolicy {
    pub fn with_min_coverage_ratio(mut self, ratio: f64) -> Self {
        self.min_coverage_ratio = ratio;
        self
    }

    pub fn with_max_unverified_refs(mut self, max: usize) -> Self {
        self.max_unverified_refs = max;
        self
    }

    pub fn with_require_non_empty_registry(mut self, require: bool) -> Self {
        self.require_non_empty_registry = require;
        self
    }
}

/// Deterministic grounding audit outcome for a synthesized artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroundingAuditReport {
    pub passed: bool,
    pub total_verified_items: usize,
    pub cited_verified_keys: Vec<String>,
    pub uncited_verified_keys: Vec<String>,
    pub unverified_cited_keys: Vec<String>,
    pub coverage_ratio: f64,
    pub failure_reasons: Vec<String>,
}
