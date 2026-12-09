use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Multi-axis evaluation score emitted by a single critic/reviewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RubricScore {
    pub overall: f64,
    #[serde(default)]
    pub sub_axes: BTreeMap<String, f64>,
    #[serde(default)]
    pub feedback: Vec<String>,
    #[serde(default)]
    pub hard_violations: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_id: Option<String>,
}

impl RubricScore {
    pub fn new(overall: f64) -> Self {
        Self {
            overall,
            sub_axes: BTreeMap::new(),
            feedback: Vec::new(),
            hard_violations: Vec::new(),
            reviewer_id: None,
        }
    }

    pub fn with_axis(mut self, name: impl Into<String>, score: f64) -> Self {
        self.sub_axes.insert(name.into(), score);
        self
    }

    pub fn with_feedback(mut self, msg: impl Into<String>) -> Self {
        self.feedback.push(msg.into());
        self
    }

    pub fn with_hard_violation(mut self, msg: impl Into<String>) -> Self {
        self.hard_violations.push(msg.into());
        self
    }

    pub fn with_reviewer_id(mut self, id: impl Into<String>) -> Self {
        self.reviewer_id = Some(id.into());
        self
    }

    pub fn is_valid(&self) -> bool {
        self.overall.is_finite() && self.sub_axes.values().all(|v| v.is_finite())
    }

    pub fn has_hard_violations(&self) -> bool {
        !self.hard_violations.is_empty()
    }

    /// Parse structured rubric JSON from raw LLM output (supports Markdown fences).
    pub fn parse_from_llm_output(raw: &str, reviewer_id: Option<&str>) -> Result<Self, String> {
        let json_slice = extract_json_object_slice(raw);
        let value: Value = serde_json::from_str(json_slice)
            .map_err(|e| format!("Failed to parse critic rubric JSON: {e}"))?;
        let obj = value
            .as_object()
            .ok_or_else(|| "Critic rubric output must be a JSON object".to_string())?;

        let overall = obj
            .get("overall")
            .or_else(|| obj.get("overall_score"))
            .or_else(|| obj.get("score"))
            .and_then(Value::as_f64)
            .ok_or_else(|| "Critic rubric JSON missing numeric 'overall' score".to_string())?;
        if !overall.is_finite() {
            return Err("Critic rubric 'overall' score must be finite".to_string());
        }

        let mut sub_axes = BTreeMap::new();
        if let Some(axes_obj) = obj
            .get("sub_axes")
            .or_else(|| obj.get("axes"))
            .or_else(|| obj.get("sub_scores"))
            .or_else(|| obj.get("scores"))
            .and_then(Value::as_object)
        {
            for (axis, val) in axes_obj {
                let Some(num) = val.as_f64() else {
                    return Err(format!("Sub-axis '{axis}' must be numeric"));
                };
                if !num.is_finite() {
                    return Err(format!("Sub-axis '{axis}' must be finite"));
                }
                sub_axes.insert(axis.clone(), num);
            }
        }

        let feedback = extract_string_list(obj, &["feedback", "critique", "suggestions"]);
        let hard_violations = extract_string_list(obj, &["hard_violations", "violations"]);

        Ok(Self {
            overall,
            sub_axes,
            feedback,
            hard_violations,
            reviewer_id: reviewer_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
        })
    }
}

fn extract_json_object_slice(raw: &str) -> &str {
    if let Some(start) = raw.find("```json") {
        let after = raw.get(start + 7..).unwrap_or("");
        let slice = match after.find("```") {
            Some(end) => after.get(..end).unwrap_or(after),
            None => after,
        };
        return slice.trim();
    }
    if let Some(start) = raw.find("```") {
        let after = raw.get(start + 3..).unwrap_or("");
        let slice = match after.find("```") {
            Some(end) => after.get(..end).unwrap_or(after),
            None => after,
        };
        return slice.trim();
    }
    if let (Some(start), Some(end)) = (raw.find('{'), raw.rfind('}')) {
        if end >= start {
            return raw.get(start..=end).unwrap_or(raw).trim();
        }
    }
    raw.trim()
}

fn extract_string_list(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Vec<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(arr) = val.as_array() {
                return arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect();
            }
            if let Some(single) = val.as_str() {
                let trimmed = single.trim();
                if !trimmed.is_empty() {
                    return vec![trimmed.to_string()];
                }
            }
        }
    }
    Vec::new()
}

/// Aggregated rubric evaluation across a panel of independent reviewers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelRubricScore {
    pub overall: f64,
    #[serde(default)]
    pub sub_axes: BTreeMap<String, f64>,
    #[serde(default)]
    pub merged_feedback: Vec<String>,
    #[serde(default)]
    pub hard_violations: Vec<String>,
    #[serde(default)]
    pub reviewer_scores: Vec<RubricScore>,
}

impl PanelRubricScore {
    /// Aggregate one or more reviewer scores into an arithmetic-mean panel scorecard.
    pub fn aggregate(scores: Vec<RubricScore>) -> Result<Self, String> {
        if scores.is_empty() {
            return Err("PanelRubricScore::aggregate requires at least one reviewer score".into());
        }
        if let Some(idx) = scores.iter().position(|s| !s.is_valid()) {
            return Err(format!("Reviewer score at index {idx} contains non-finite values"));
        }

        let count = scores.len() as f64;
        let overall = scores.iter().map(|s| s.overall).sum::<f64>() / count;

        let mut axis_accum: BTreeMap<String, (f64, usize)> = BTreeMap::new();
        let mut merged_feedback = Vec::new();
        let mut seen_feedback = HashSet::new();
        let mut hard_violations = Vec::new();
        let mut seen_violations = HashSet::new();

        for score in &scores {
            for (axis, val) in &score.sub_axes {
                let entry = axis_accum.entry(axis.clone()).or_insert((0.0, 0));
                entry.0 += *val;
                entry.1 += 1;
            }
            for item in &score.feedback {
                let trimmed = item.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let formatted = match score.reviewer_id.as_deref() {
                    Some(id) if !id.trim().is_empty() => format!("[{id}] {trimmed}"),
                    _ => trimmed.to_string(),
                };
                if seen_feedback.insert(formatted.clone()) {
                    merged_feedback.push(formatted);
                }
            }
            for violation in &score.hard_violations {
                let trimmed = violation.trim();
                if !trimmed.is_empty() && seen_violations.insert(trimmed.to_string()) {
                    hard_violations.push(trimmed.to_string());
                }
            }
        }

        let sub_axes = axis_accum
            .into_iter()
            .filter_map(|(k, (sum, n))| (n > 0).then_some((k, sum / (n as f64))))
            .collect();

        Ok(Self {
            overall,
            sub_axes,
            merged_feedback,
            hard_violations,
            reviewer_scores: scores,
        })
    }
}

fn default_max_rounds() -> usize {
    3
}
fn default_reviewers_per_round() -> usize {
    3
}
fn default_true() -> bool {
    true
}
fn default_tie_epsilon() -> f64 {
    1e-6
}
fn default_max_consecutive_reverts() -> usize {
    1
}

/// Governance policy controlling iterative multi-critic refinement (PaperOrchestra 3x3 defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefinementPolicy {
    #[serde(default = "default_max_rounds")]
    pub max_rounds: usize,
    #[serde(default = "default_reviewers_per_round")]
    pub reviewers_per_round: usize,
    #[serde(default = "default_true")]
    pub accept_tie_if_sub_axes_non_negative: bool,
    #[serde(default = "default_tie_epsilon")]
    pub tie_epsilon: f64,
    #[serde(default)]
    pub min_overall_improvement: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_single_axis_regression: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_overall_score: Option<f64>,
    #[serde(default = "default_true")]
    pub halt_on_regression: bool,
    #[serde(default = "default_max_consecutive_reverts")]
    pub max_consecutive_reverts: usize,
}

impl Default for RefinementPolicy {
    fn default() -> Self {
        Self {
            max_rounds: default_max_rounds(),
            reviewers_per_round: default_reviewers_per_round(),
            accept_tie_if_sub_axes_non_negative: true,
            tie_epsilon: default_tie_epsilon(),
            min_overall_improvement: 0.0,
            max_single_axis_regression: None,
            target_overall_score: None,
            halt_on_regression: true,
            max_consecutive_reverts: default_max_consecutive_reverts(),
        }
    }
}

impl RefinementPolicy {
    pub fn with_max_rounds(mut self, rounds: usize) -> Self {
        self.max_rounds = rounds;
        self
    }

    pub fn with_reviewers_per_round(mut self, count: usize) -> Self {
        self.reviewers_per_round = count.max(1);
        self
    }

    pub fn with_target_score(mut self, score: f64) -> Self {
        self.target_overall_score = Some(score);
        self
    }

    pub fn with_halt_on_regression(mut self, halt: bool) -> Self {
        self.halt_on_regression = halt;
        self
    }

    pub fn with_max_consecutive_reverts(mut self, limit: usize) -> Self {
        self.max_consecutive_reverts = limit;
        self
    }

    pub fn with_max_single_axis_regression(mut self, max_drop: f64) -> Self {
        self.max_single_axis_regression = Some(max_drop.abs());
        self
    }
}
