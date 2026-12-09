use super::types::{PanelRubricScore, RefinementPolicy};
use serde::{Deserialize, Serialize};

/// Outcome of evaluating a revised artifact against the current best snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum MonotonicDecision {
    AcceptImproved {
        overall_delta: f64,
        net_sub_axis_delta: f64,
    },
    AcceptTieNonNegative {
        overall_delta: f64,
        net_sub_axis_delta: f64,
    },
    RevertRegressed {
        reason: String,
        overall_delta: f64,
        net_sub_axis_delta: f64,
    },
    RevertHardViolation {
        violations: Vec<String>,
    },
}

impl MonotonicDecision {
    pub fn is_accepted(&self) -> bool {
        matches!(
            self,
            Self::AcceptImproved { .. } | Self::AcceptTieNonNegative { .. }
        )
    }
}

/// Deterministic PaperOrchestra monotonic gate with sub-axis tie-breaking and violation guard.
pub fn evaluate_monotonic_gate(
    best: &PanelRubricScore,
    candidate: &PanelRubricScore,
    policy: &RefinementPolicy,
) -> MonotonicDecision {
    if !candidate.hard_violations.is_empty() {
        return MonotonicDecision::RevertHardViolation {
            violations: candidate.hard_violations.clone(),
        };
    }
    if !best.overall.is_finite() || !candidate.overall.is_finite() {
        return MonotonicDecision::RevertRegressed {
            reason: "Non-finite overall score detected".to_string(),
            overall_delta: 0.0,
            net_sub_axis_delta: 0.0,
        };
    }

    let eps = if policy.tie_epsilon.is_finite() && policy.tie_epsilon >= 0.0 {
        policy.tie_epsilon
    } else {
        1e-6
    };
    let overall_delta = candidate.overall - best.overall;

    let mut net_sub_axis_delta = 0.0;
    let mut axis_violation: Option<String> = None;
    for (axis, best_val) in &best.sub_axes {
        if let Some(cand_val) = candidate.sub_axes.get(axis) {
            if !best_val.is_finite() || !cand_val.is_finite() {
                continue;
            }
            let delta = *cand_val - *best_val;
            net_sub_axis_delta += delta;
            if let Some(limit) = policy.max_single_axis_regression {
                if limit.is_finite() && delta < -(limit.abs() + eps) && axis_violation.is_none() {
                    axis_violation = Some(format!(
                        "Sub-axis '{axis}' regressed by {:.4} (limit -{:.4})",
                        delta,
                        limit.abs()
                    ));
                }
            }
        }
    }

    if let Some(reason) = axis_violation {
        return MonotonicDecision::RevertRegressed {
            reason,
            overall_delta,
            net_sub_axis_delta,
        };
    }

    let min_improvement = if policy.min_overall_improvement.is_finite() {
        policy.min_overall_improvement.max(0.0)
    } else {
        0.0
    };
    let accept_threshold = eps.max(min_improvement);

    if overall_delta > accept_threshold {
        MonotonicDecision::AcceptImproved {
            overall_delta,
            net_sub_axis_delta,
        }
    } else if overall_delta.abs() <= eps {
        if policy.accept_tie_if_sub_axes_non_negative && net_sub_axis_delta >= -eps {
            MonotonicDecision::AcceptTieNonNegative {
                overall_delta,
                net_sub_axis_delta,
            }
        } else {
            let reason = if !policy.accept_tie_if_sub_axes_non_negative {
                "Overall score tied and tie-acceptance is disabled".to_string()
            } else {
                format!(
                    "Overall score tied ({overall_delta:.4}) with negative net sub-axis delta ({net_sub_axis_delta:.4})"
                )
            };
            MonotonicDecision::RevertRegressed {
                reason,
                overall_delta,
                net_sub_axis_delta,
            }
        }
    } else {
        MonotonicDecision::RevertRegressed {
            reason: format!(
                "Overall score delta ({overall_delta:.4}) did not improve by required threshold ({accept_threshold:.4})"
            ),
            overall_delta,
            net_sub_axis_delta,
        }
    }
}
