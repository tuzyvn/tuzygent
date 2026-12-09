use super::matcher::{extract_reference_keys, normalized_levenshtein_similarity};
use super::types::{
    CandidateReference, EvidenceItem, GroundingAuditReport, GroundingPolicy, RejectedCandidate,
    VerificationMatchPolicy, VerifiedEvidenceEntry,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Authoritative registry of verified evidence items used to ground synthesized artifacts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRegistry {
    #[serde(default)]
    pub entries: BTreeMap<String, VerifiedEvidenceEntry>,
}

impl EvidenceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_verified(
        &mut self,
        item: EvidenceItem,
        similarity: f64,
        matched_from: impl Into<String>,
    ) {
        let key = item.id.clone();
        let entry = VerifiedEvidenceEntry {
            item,
            similarity,
            matched_from: matched_from.into(),
        };
        match self.entries.get(&key) {
            Some(existing) if existing.similarity >= entry.similarity => {}
            _ => {
                self.entries.insert(key, entry);
            }
        }
    }

    pub fn from_verified_items(items: Vec<EvidenceItem>) -> Self {
        let mut reg = Self::new();
        for item in items {
            let title = item.title.clone();
            reg.insert_verified(item, 1.0, title);
        }
        reg
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains_key(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Match candidates against an authoritative catalog using fuzzy Levenshtein & temporal cutoff.
    pub fn verify_candidates(
        candidates: &[CandidateReference],
        catalog: &[EvidenceItem],
        policy: &VerificationMatchPolicy,
    ) -> (Self, Vec<RejectedCandidate>) {
        let mut registry = Self::new();
        let mut rejected = Vec::new();
        let threshold = if policy.min_title_similarity.is_finite() {
            policy.min_title_similarity.clamp(0.0, 1.0)
        } else {
            0.80
        };

        for cand in candidates {
            let mut best_valid: Option<(&EvidenceItem, f64)> = None;
            let mut best_temporal_blocked: Option<(&EvidenceItem, f64, i32)> = None;
            let mut best_overall_sim = 0.0_f64;

            for item in catalog {
                let sim = normalized_levenshtein_similarity(&cand.requested_title, &item.title);
                if sim > best_overall_sim {
                    best_overall_sim = sim;
                }
                if let (Some(cutoff), Some(pub_year)) =
                    (policy.max_published_year, item.published_year)
                {
                    if pub_year > cutoff {
                        if sim >= threshold
                            && best_temporal_blocked.is_none_or(|(_, s, _)| sim > s)
                        {
                            best_temporal_blocked = Some((item, sim, pub_year));
                        }
                        continue;
                    }
                }
                if best_valid.is_none_or(|(_, s)| sim > s) {
                    best_valid = Some((item, sim));
                }
            }

            if let Some((item, sim)) = best_valid {
                if sim >= threshold {
                    registry.insert_verified(item.clone(), sim, cand.requested_title.clone());
                    continue;
                }
            }

            if let Some((item, sim, pub_year)) = best_temporal_blocked {
                let cutoff = policy.max_published_year.unwrap_or(pub_year);
                rejected.push(RejectedCandidate {
                    requested_title: cand.requested_title.clone(),
                    reason: format!(
                        "Matched '{}' ({}) published in {pub_year} exceeds temporal cutoff {cutoff}",
                        item.title, item.id
                    ),
                    best_similarity: sim,
                });
            } else {
                rejected.push(RejectedCandidate {
                    requested_title: cand.requested_title.clone(),
                    reason: format!(
                        "No catalog entry met minimum title similarity ({threshold:.2})"
                    ),
                    best_similarity: best_overall_sim,
                });
            }
        }

        (registry, rejected)
    }

    /// Audit synthesized text for unverified references and verified-evidence coverage.
    pub fn audit_artifact(&self, artifact: &str, policy: &GroundingPolicy) -> GroundingAuditReport {
        let extracted = extract_reference_keys(artifact);
        let mut cited_verified_keys = Vec::new();
        let mut unverified_cited_keys = Vec::new();
        let mut cited_set = BTreeSet::new();

        for key in extracted {
            if self.entries.contains_key(&key) {
                cited_set.insert(key.clone());
                cited_verified_keys.push(key);
            } else {
                unverified_cited_keys.push(key);
            }
        }

        let uncited_verified_keys: Vec<String> = self
            .entries
            .keys()
            .filter(|k| !cited_set.contains(*k))
            .cloned()
            .collect();

        let total_verified_items = self.entries.len();
        let coverage_ratio = if total_verified_items == 0 {
            if policy.require_non_empty_registry {
                0.0
            } else {
                1.0
            }
        } else {
            (cited_verified_keys.len() as f64) / (total_verified_items as f64)
        };

        let mut failure_reasons = Vec::new();
        if total_verified_items == 0 && policy.require_non_empty_registry {
            failure_reasons.push(
                "Evidence registry is empty while require_non_empty_registry is enabled"
                    .to_string(),
            );
        }
        if unverified_cited_keys.len() > policy.max_unverified_refs {
            failure_reasons.push(format!(
                "Found {} unverified reference(s) (max allowed {}): [{}]",
                unverified_cited_keys.len(),
                policy.max_unverified_refs,
                unverified_cited_keys.join(", ")
            ));
        }
        let min_cov = if policy.min_coverage_ratio.is_finite() {
            policy.min_coverage_ratio.clamp(0.0, 1.0)
        } else {
            0.80
        };
        if total_verified_items > 0 && coverage_ratio + 1e-9 < min_cov {
            failure_reasons.push(format!(
                "Evidence coverage ratio {:.2} is below required minimum {:.2} ({}/{} verified items cited)",
                coverage_ratio,
                min_cov,
                cited_verified_keys.len(),
                total_verified_items
            ));
        }

        GroundingAuditReport {
            passed: failure_reasons.is_empty(),
            total_verified_items,
            cited_verified_keys,
            uncited_verified_keys,
            unverified_cited_keys,
            coverage_ratio,
            failure_reasons,
        }
    }
}
