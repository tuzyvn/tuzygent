use agent_domain::{
    extract_reference_keys, normalized_levenshtein_similarity, CandidateReference, EvidenceItem,
    EvidenceRegistry, GroundingPolicy, VerificationMatchPolicy,
};

#[test]
fn normalized_levenshtein_similarity_handles_case_whitespace_typos_and_unicode() {
    assert!((normalized_levenshtein_similarity("", "") - 1.0).abs() < 1e-9);
    assert!((normalized_levenshtein_similarity("abc", "") - 0.0).abs() < 1e-9);
    assert!(
        (normalized_levenshtein_similarity(
            "  Attention   Is All You Need ",
            "attention is all you need"
        ) - 1.0)
            .abs()
            < 1e-9
    );

    let typo_sim = normalized_levenshtein_similarity(
        "PaperOrchestra: Multi-Agent Framework",
        "PaperOrchestra: Multi-Agent Framewrok",
    );
    assert!(typo_sim > 0.90, "expected high typo similarity, got {typo_sim}");

    let unicode_sim =
        normalized_levenshtein_similarity("Đánh giá kiến trúc", "đánh giá kiến trúc");
    assert!((unicode_sim - 1.0).abs() < 1e-9);
}

#[test]
fn extract_reference_keys_supports_pandoc_generic_and_latex_formats() {
    let text = r#"
Prior systems [@smith2024; @doe2025] and internal RFC [ref:rfc-0042] showed gains.
Furthermore \cite{vaswani2017, devlin2018} and \citep[see][p. 12]{brown2020} confirm this,
alongside \citet{song2026}.
"#;
    let keys = extract_reference_keys(text);
    let expected: Vec<&str> = vec![
        "brown2020",
        "devlin2018",
        "doe2025",
        "rfc-0042",
        "smith2024",
        "song2026",
        "vaswani2017",
    ];
    let actual: Vec<&str> = keys.iter().map(String::as_str).collect();
    assert_eq!(actual, expected);
}

#[test]
fn evidence_registry_verifies_candidates_with_fuzzy_match_and_temporal_cutoff() {
    let catalog = vec![
        EvidenceItem::new("smith2024", "Scaling Multi-Agent Verification Loops")
            .with_published_year(2024)
            .with_source_uri("https://example.org/smith2024"),
        EvidenceItem::new("future2027", "Post-Cutoff Paper Title")
            .with_published_year(2027),
    ];

    let candidates = vec![
        CandidateReference::new("scaling multi-agent verification loop"),
        CandidateReference::new("scaling   multi-agent verification loops"),
        CandidateReference::new("Post-Cutoff Paper Title"),
        CandidateReference::new("Completely Fabricated Reference Title"),
    ];

    let policy = VerificationMatchPolicy {
        min_title_similarity: 0.85,
        max_published_year: Some(2025),
    };
    let (registry, rejected) = EvidenceRegistry::verify_candidates(&candidates, &catalog, &policy);

    assert_eq!(registry.len(), 1);
    assert!(registry.contains_key("smith2024"));
    assert!(!registry.contains_key("future2027"));
    assert_eq!(rejected.len(), 2);
    assert!(rejected
        .iter()
        .any(|r| r.requested_title == "Post-Cutoff Paper Title" && r.reason.contains("cutoff 2025")));
    assert!(rejected
        .iter()
        .any(|r| r.requested_title == "Completely Fabricated Reference Title"));
}

#[test]
fn evidence_registry_audit_blocks_hallucinations_and_under_coverage() {
    let registry = EvidenceRegistry::from_verified_items(vec![
        EvidenceItem::new("ev1", "Evidence One"),
        EvidenceItem::new("ev2", "Evidence Two"),
        EvidenceItem::new("ev3", "Evidence Three"),
        EvidenceItem::new("ev4", "Evidence Four"),
        EvidenceItem::new("ev5", "Evidence Five"),
    ]);
    let policy = GroundingPolicy::default().with_min_coverage_ratio(0.80);

    // 4/5 = 0.80 -> passes
    let good = "Design follows [@ev1; @ev2] and [ref:ev3] plus \\cite{ev4}.";
    let good_report = registry.audit_artifact(good, &policy);
    assert!(good_report.passed, "failures: {:?}", good_report.failure_reasons);
    assert_eq!(good_report.uncited_verified_keys, vec!["ev5"]);
    assert!((good_report.coverage_ratio - 0.80).abs() < 1e-9);

    // Hallucinated ref -> fails
    let hallucinated = "Design follows [@ev1; @ev2; @ev3; @ev4; @ghost999].";
    let hall_report = registry.audit_artifact(hallucinated, &policy);
    assert!(!hall_report.passed);
    assert_eq!(hall_report.unverified_cited_keys, vec!["ghost999"]);

    // Under-coverage (2/5 = 0.40 < 0.80) -> fails
    let sparse = "Only [@ev1] and [ref:ev2] are cited.";
    let sparse_report = registry.audit_artifact(sparse, &policy);
    assert!(!sparse_report.passed);
    assert!((sparse_report.coverage_ratio - 0.40).abs() < 1e-9);

    // Empty registry: passes by default unless require_non_empty_registry or unverified ref cited
    let empty_reg = EvidenceRegistry::new();
    assert!(empty_reg
        .audit_artifact("Plain narrative without citations.", &GroundingPolicy::default())
        .passed);
    assert!(!empty_reg
        .audit_artifact(
            "Plain narrative without citations.",
            &GroundingPolicy::default().with_require_non_empty_registry(true)
        )
        .passed);
    assert!(!empty_reg
        .audit_artifact("Cites [ref:ghost].", &GroundingPolicy::default())
        .passed);
}
