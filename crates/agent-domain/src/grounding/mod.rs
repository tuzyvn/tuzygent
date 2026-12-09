mod matcher;
mod registry;
mod types;

pub use matcher::{extract_reference_keys, normalized_levenshtein_similarity};
pub use registry::EvidenceRegistry;
pub use types::{
    CandidateReference, EvidenceItem, GroundingAuditReport, GroundingPolicy, RejectedCandidate,
    VerificationMatchPolicy, VerifiedEvidenceEntry,
};
