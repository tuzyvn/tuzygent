use agent_domain::{
    evaluate_monotonic_gate, MonotonicDecision, PanelRubricScore, RefinementPolicy, RubricScore,
};

#[test]
fn rubric_score_parses_fenced_and_aliased_json_and_rejects_invalid() {
    let fenced = r#"Here is my review:
```json
{
  "overall_score": 7.5,
  "axes": { "soundness": 8.0, "clarity": 7.0 },
  "critique": ["Clarify theorem assumptions", "Add ablation table"],
  "violations": ["Missing baseline comparison"]
}
```"#;
    let parsed = RubricScore::parse_from_llm_output(fenced, Some("rev-1"))
        .expect("fenced JSON with aliases should parse");
    assert_eq!(parsed.overall, 7.5);
    assert_eq!(parsed.sub_axes.get("soundness").copied(), Some(8.0));
    assert_eq!(parsed.sub_axes.get("clarity").copied(), Some(7.0));
    assert_eq!(parsed.feedback.len(), 2);
    assert_eq!(parsed.hard_violations, vec!["Missing baseline comparison"]);
    assert_eq!(parsed.reviewer_id.as_deref(), Some("rev-1"));
    assert!(parsed.is_valid());
    assert!(parsed.has_hard_violations());

    let raw = r#"Prefix {"score": 8.2, "sub_scores": {"novelty": 8.5}, "suggestions": "Tighten abstract"} suffix"#;
    let parsed_raw =
        RubricScore::parse_from_llm_output(raw, None).expect("raw JSON object should parse");
    assert_eq!(parsed_raw.overall, 8.2);
    assert_eq!(parsed_raw.sub_axes.get("novelty").copied(), Some(8.5));
    assert_eq!(parsed_raw.feedback, vec!["Tighten abstract"]);
    assert!(!parsed_raw.has_hard_violations());

    assert!(RubricScore::parse_from_llm_output("not json", None).is_err());
    assert!(RubricScore::parse_from_llm_output(r#"{"feedback": ["ok"]}"#, None).is_err());
    assert!(RubricScore::parse_from_llm_output(
        r#"{"overall": 7.0, "sub_axes": {"clarity": "high"}}"#,
        None
    )
    .is_err());
}

#[test]
fn panel_rubric_score_aggregates_averages_feedback_and_violations() {
    let s1 = RubricScore::new(6.0)
        .with_reviewer_id("r1")
        .with_axis("soundness", 6.0)
        .with_axis("clarity", 7.0)
        .with_feedback("Add error bounds")
        .with_hard_violation("Unverified claim");
    let s2 = RubricScore::new(8.0)
        .with_reviewer_id("r2")
        .with_axis("soundness", 8.0)
        .with_axis("clarity", 5.0)
        .with_axis("coverage", 9.0)
        .with_feedback("Add error bounds")
        .with_hard_violation("Unverified claim")
        .with_hard_violation("Overlong summary");

    let panel = PanelRubricScore::aggregate(vec![s1, s2]).expect("panel aggregation should succeed");
    assert!((panel.overall - 7.0).abs() < 1e-9);
    assert!((panel.sub_axes["soundness"] - 7.0).abs() < 1e-9);
    assert!((panel.sub_axes["clarity"] - 6.0).abs() < 1e-9);
    assert!((panel.sub_axes["coverage"] - 9.0).abs() < 1e-9);
    assert_eq!(
        panel.merged_feedback,
        vec!["[r1] Add error bounds", "[r2] Add error bounds"]
    );
    assert_eq!(
        panel.hard_violations,
        vec!["Unverified claim", "Overlong summary"]
    );

    assert!(PanelRubricScore::aggregate(vec![]).is_err());
    assert!(PanelRubricScore::aggregate(vec![RubricScore::new(f64::NAN)]).is_err());
}

#[test]
fn monotonic_gate_handles_improve_tie_regress_axis_limit_and_violations() {
    let policy = RefinementPolicy::default();
    let best = PanelRubricScore::aggregate(vec![RubricScore::new(7.0)
        .with_axis("soundness", 7.0)
        .with_axis("clarity", 7.0)])
    .expect("valid best");

    // 1. Strict overall improvement -> AcceptImproved
    let improved = PanelRubricScore::aggregate(vec![RubricScore::new(7.5)
        .with_axis("soundness", 7.5)
        .with_axis("clarity", 7.5)])
    .expect("valid improved");
    assert!(matches!(
        evaluate_monotonic_gate(&best, &improved, &policy),
        MonotonicDecision::AcceptImproved { .. }
    ));

    // 2. Exact overall tie with net non-negative sub-axis delta (even with new invented axis) -> AcceptTieNonNegative
    let tie_positive = PanelRubricScore::aggregate(vec![RubricScore::new(7.0)
        .with_axis("soundness", 7.2)
        .with_axis("clarity", 6.9)
        .with_axis("bonus", 10.0)])
    .expect("valid tie positive");
    let dec_tie_pos = evaluate_monotonic_gate(&best, &tie_positive, &policy);
    assert!(matches!(
        dec_tie_pos,
        MonotonicDecision::AcceptTieNonNegative {
            net_sub_axis_delta,
            ..
        } if (net_sub_axis_delta - 0.1).abs() < 1e-9
    ));
    assert!(dec_tie_pos.is_accepted());

    // 3. Exact overall tie with net negative sub-axis delta -> RevertRegressed
    let tie_negative = PanelRubricScore::aggregate(vec![RubricScore::new(7.0)
        .with_axis("soundness", 6.5)
        .with_axis("clarity", 7.2)
        .with_axis("invented_padding", 99.0)])
    .expect("valid tie negative");
    let dec_tie_neg = evaluate_monotonic_gate(&best, &tie_negative, &policy);
    assert!(matches!(
        dec_tie_neg,
        MonotonicDecision::RevertRegressed { .. }
    ));
    assert!(!dec_tie_neg.is_accepted());

    // 4. Overall drop -> RevertRegressed
    let dropped = PanelRubricScore::aggregate(vec![RubricScore::new(6.8)
        .with_axis("soundness", 8.0)
        .with_axis("clarity", 8.0)])
    .expect("valid dropped");
    assert!(matches!(
        evaluate_monotonic_gate(&best, &dropped, &policy),
        MonotonicDecision::RevertRegressed { .. }
    ));

    // 5. Hard violation overrides even higher overall score -> RevertHardViolation
    let violated = PanelRubricScore::aggregate(vec![RubricScore::new(9.5)
        .with_axis("soundness", 9.5)
        .with_hard_violation("Fabricated metric")])
    .expect("valid violated");
    assert!(matches!(
        evaluate_monotonic_gate(&best, &violated, &policy),
        MonotonicDecision::RevertHardViolation { .. }
    ));

    // 6. Single-axis regression cap blocks improvement if one axis tanks
    let capped_policy = RefinementPolicy::default().with_max_single_axis_regression(0.5);
    let imbalanced = PanelRubricScore::aggregate(vec![RubricScore::new(7.8)
        .with_axis("soundness", 6.2)
        .with_axis("clarity", 9.4)])
    .expect("valid imbalanced");
    assert!(matches!(
        evaluate_monotonic_gate(&best, &imbalanced, &capped_policy),
        MonotonicDecision::RevertRegressed { .. }
    ));

    // 7. Tie acceptance disabled -> exact tie reverts
    let strict_policy = RefinementPolicy {
        accept_tie_if_sub_axes_non_negative: false,
        ..Default::default()
    };
    assert!(matches!(
        evaluate_monotonic_gate(&best, &tie_positive, &strict_policy),
        MonotonicDecision::RevertRegressed { .. }
    ));
}
