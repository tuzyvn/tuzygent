pub mod compute_adapters;
pub mod engine;
pub mod traits;
pub mod types;

#[cfg(test)]
mod tests;

pub use compute_adapters::{EngineArtifactRefiner, EngineCriticPanel};
pub use engine::MonotonicRefinementEngine;
pub use traits::{ArtifactEvaluator, ArtifactRefiner};
pub use types::{RefinementOutcome, RefinementRoundRecord, RefinementStopReason};
