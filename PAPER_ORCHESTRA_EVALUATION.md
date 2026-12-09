# Đánh giá và Áp dụng `google-research/paper-orchestra` vào Tuzygent

**Ngày đánh giá & triển khai:** `2026-11-21`  
**Nguồn tham chiếu:** [google-research/paper-orchestra](https://github.com/google-research/paper-orchestra) (`arXiv:2604.05018` — *"PaperOrchestra: A Multi-Agent Framework for Automated AI Research Paper Writing"*).  
**Phạm vi áp dụng:** Các crate lõi của Tuzygent (`agent-domain`, `agent-runtime`, `agent-core`, `agent-cli`), giữ nguyên kiến trúc 100% Rust, độc lập miền (domain-agnostic) và không phụ thuộc vào chuỗi công cụ học thuật Python/LaTeX.

---

## 1. Tổng quan kiến trúc PaperOrchestra & Cơ sở thực nghiệm

PaperOrchestra là framework đa tác tử điều phối **5 tác tử chuyên biệt** để biến tài liệu thô trước khi viết (ý tưởng rời rạc, log thực nghiệm, bảng số liệu) cùng template hội nghị thành bản thảo hoàn chỉnh:

1. **Outline Agent**: Sinh bản thiết kế JSON (`outline.json`) gồm kế hoạch viết theo mục, kế hoạch trực quan hóa và gợi ý đồ thị trích dẫn.
2. **Plotting Agent** *(rẽ nhánh song song)*: Tạo biểu đồ/sơ đồ qua vòng lặp nội bộ có VLM critic (PaperBanana).
3. **Literature Review Agent** *(rẽ nhánh song song)*: Tìm kiếm ứng viên qua web search, xác minh từng tài liệu bằng Semantic Scholar API (so khớp tiêu đề mờ theo Levenshtein + lọc mốc thời gian theo hạn nộp), dựng kho `.bib` và kiểm soát tỷ lệ phủ trích dẫn.
4. **Section Writing Agent**: Tổng hợp khung JSON, hình vẽ, kho trích dẫn đã xác minh và log thực nghiệm thành bản thảo đầy đủ.
5. **Content Refinement Agent (3×3 Monotonic Loop)**: Chạy tối đa 3 vòng phản biện mô phỏng (*AgentReview*) với **cổng chấp nhận đơn điệu (monotonic gate)**: chỉ giữ bản sửa khi điểm tổng tăng hoặc hòa điểm với tổng biến thiên các trục thành phần không âm; nếu suy giảm sẽ **rollback về snapshot trước đó và dừng vòng lặp**.

### Kết quả Ablation đáng chú ý từ bài báo
- **Vòng lặp Refinement đơn điệu**: Nghiên cứu ablation trên PaperWritingBench (200 bài báo CVPR/ICLR) cho thấy loại bỏ bước tinh chỉnh làm giảm mạnh chất lượng; áp dụng vòng lặp này giúp tăng **+19% (CVPR)** đến **+22% (ICLR)** tỷ lệ chấp nhận mô phỏng và đạt tỷ lệ thắng **79%–81%** khi so cặp với bản nháp chưa tinh chỉnh.
- **Kho trích dẫn xác minh qua API + Ràng buộc tỷ lệ phủ**: Tăng số trích dẫn xác thực từ **9–14** (ở baseline tự hành thông thường) lên **~46–48**, tiệm cận mức bài viết của con người (**~59**), đồng thời triệt tiêu trích dẫn ảo.

---

## 2. Đánh giá đối chiếu với Kiến trúc Tuzygent

| Thành phần của PaperOrchestra | Quyết định | Hiện trạng Tuzygent trước đây & Lý do kỹ thuật |
|---|---|---|
| **Monotonic Content Refinement Loop (3×3 + Sub-axis Tie-breaker + Rollback)** | **Áp dụng đầy đủ (Adopt)** | Tuzygent đã có `TournamentExecutor` + `AutoJudge` (Best-of-N một lượt) và retry khi lỗi thực thi trong OODA/DAG, nhưng chưa có vòng lặp phản biện–chỉnh sửa nhiều vòng với cổng đơn điệu theo đa trục và cơ chế tự động rollback khi chất lượng tụt. |
| **Evidence Grounding Registry (Fuzzy Levenshtein + Temporal Cutoff + Coverage Gate)** | **Áp dụng dạng tổng quát (Adapt)** | Cơ chế xác minh ứng viên so với danh mục chuẩn và ép tỷ lệ phủ trích dẫn giải quyết trực tiếp bài toán chống bịa nguồn cho mọi tài liệu kỹ thuật/kiểm toán/báo cáo của Tuzygent, mà không cần cứng hóa với Semantic Scholar HTTP client. |
| **JSON Blueprint Contract & Parallel Fork/Join Branches** | **Áp dụng đầy đủ (Adopt)** | `WorkflowOrchestrator` đã có `WorkflowPortType::JsonObject` ở tầng `validate_workflow` (`dry_run`), nhưng vòng lặp thực thi trước đây chạy tuần tự từng node trên `VecDeque` và chưa kiểm chứng `required_keys` của output LLM tại runtime. |
| **5-Stage Synthesis Topology** | **Áp dụng làm template (Adapt)** | Đóng gói luồng 5 giai đoạn chuẩn thành builder `WorkflowDefinition::orchestrated_synthesis(...)` tái sử dụng toàn bộ `ExecutionService`, `SandboxConfig`, `ProvenanceEnvelope` và các `ComputeEngine` của Tuzygent. |
| **LaTeX Compiler (`pdflatex`), PaperBanana VLM, Streamlit UI, Semantic Scholar Client** | **Loại trừ (Exclude)** | Các thành phần đặc thù xuất bản học thuật Python/LaTeX nằm ngoài lõi nền tảng đa tác tử tổng quát của Tuzygent; khi có nhu cầu chuyên biệt có thể nối qua `toolNode` hoặc MCP server (`mcp_gateway`). |

---

## 3. Sơ đồ luồng tổng hợp 5 giai đoạn trong Tuzygent

```mermaid
flowchart TD
    T["Input Materials (triggerNode)"] --> O["Blueprint Outline (agentNode + JsonObject Contract)"]
    O -->|"Wave-Parallel Fork"| B1["Branch 1: Evidence Grounding (agentNode)"]
    O -->|"Wave-Parallel Fork"| B2["Branch 2: Quantitative Analysis (agentNode)"]
    B1 -->|"Join"| S["Section Synthesis (agentNode)"]
    B2 -->|"Join"| S
    S --> G["Anti-Hallucination Gate (groundingGateNode)"]
    G -->|"Passed"| R["3x3 Monotonic Refinement (refinementNode)"]
    G -->|"Unverified Ref / Low Coverage"| F["Failed & Block Downstream"]
    R -->|"Score Improved / Non-negative Tie"| R
    R -->|"Regressed / Hard Violation"| RB["Rollback Best Snapshot & Halt"]
```

---

## 4. Đặc tả kỹ thuật các trụ cột đã triển khai

### 4.1. Trụ cột 1 — Multi-Axis Monotonic Refinement (`agent-domain::refinement` & `agent-runtime::refinement`)

- **Domain types & Gate** ([`crates/agent-domain/src/refinement/mod.rs`](crates/agent-domain/src/refinement/mod.rs)):
  - [`types.rs`](crates/agent-domain/src/refinement/types.rs):
    - `RubricScore`: điểm tổng `overall`, map các trục thành phần `sub_axes`, `feedback`, `hard_violations`, `reviewer_id`. Hàm `RubricScore::parse_from_llm_output` trích xuất JSON từ block Markdown (` ```json `, ` ``` `, hoặc `{ ... }`) và chấp nhận các alias phổ biến (`overall` | `overall_score` | `score`, `sub_axes` | `axes` | `sub_scores` | `scores`, `feedback` | `critique` | `suggestions`, `hard_violations` | `violations`), từ chối số không hữu hạn (`NaN`/`Inf`).
    - `PanelRubricScore::aggregate`: tính trung bình cộng `overall` và từng trục trong `sub_axes`, gộp và khử trùng lặp `feedback` (gắn tiền tố `[reviewer_id]` khi có) và `hard_violations`.
    - `RefinementPolicy`: cấu hình mặc định chuẩn PaperOrchestra 3×3 (`max_rounds = 3`, `reviewers_per_round = 3`, `accept_tie_if_sub_axes_non_negative = true`, `tie_epsilon = 1e-6`, `min_overall_improvement = 0.0`, `max_single_axis_regression = None`, `target_overall_score = None`, `halt_on_regression = true`, `max_consecutive_reverts = 1`).
  - [`gate.rs`](crates/agent-domain/src/refinement/gate.rs):
    - `MonotonicDecision`: `AcceptImproved`, `AcceptTieNonNegative`, `RevertRegressed`, `RevertHardViolation`.
    - `evaluate_monotonic_gate(best, candidate, policy)`:
      1. Chặn ngay thành `RevertHardViolation` nếu `candidate.hard_violations` khác rỗng.
      2. Tính `net_sub_axis_delta` **chỉ trên các trục đã tồn tại trong `best.sub_axes`** (bỏ qua trục mới do critic tự bịa để chống lách tie-breaker); nếu vi phạm `max_single_axis_regression` trả về `RevertRegressed`.
      3. Nếu `overall_delta > eps.max(min_overall_improvement)` → `AcceptImproved`.
      4. Nếu `|overall_delta| <= eps` và `accept_tie_if_sub_axes_non_negative && net_sub_axis_delta >= -eps` → `AcceptTieNonNegative`.
      5. Mọi trường hợp còn lại → `RevertRegressed`.
- **Runtime engine & adapters** ([`crates/agent-runtime/src/refinement/mod.rs`](crates/agent-runtime/src/refinement/mod.rs)):
  - [`traits.rs`](crates/agent-runtime/src/refinement/traits.rs): trait `ArtifactEvaluator` và `ArtifactRefiner`.
  - [`types.rs`](crates/agent-runtime/src/refinement/types.rs): `RefinementRoundRecord`, `RefinementStopReason` (`TargetScoreReached`, `RegressionHalt`, `MaxConsecutiveReverts`, `MaxRoundsReached`, `EvaluatorError`, `RefinerError`), `RefinementOutcome`.
  - [`engine.rs`](crates/agent-runtime/src/refinement/engine.rs): `MonotonicRefinementEngine` đánh giá bản gốc (round 0), chạy tối đa `max_rounds` vòng sửa–chấm, áp dụng kiểm tra grounding ở mọi vòng (nếu có), bảo toàn snapshot tốt nhất ngay cả khi evaluator/refiner phát sinh lỗi ở vòng sau, và phát các sự kiện `refinement.round.accepted`, `refinement.round.reverted`, `refinement.completed` lên `InterAgentBus`.
  - [`compute_adapters.rs`](crates/agent-runtime/src/refinement/compute_adapters.rs):
    - `EngineCriticPanel`: chạy đồng thời hội đồng phản biện qua `futures::future::join_all` với 3 góc nhìn mặc định (Technical Soundness, Clarity & Narrative Coherence, Adversarial Edge-Case & Grounding Audit), bọc artifact đầu vào bằng `wrap_with_provenance(..., ProvenanceAuthority::InformationOnly, ...)` chống prompt injection và lọc secret qua `redact_secrets_in_text`.
    - `EngineArtifactRefiner`: chuyển hóa critique thành chỉ dẫn sửa bài giữ nguyên trích dẫn đã xác minh.

### 4.2. Trụ cột 2 — Evidence Grounding & Anti-Hallucination Gate (`agent-domain::grounding`)

Triển khai tại [`crates/agent-domain/src/grounding/mod.rs`](crates/agent-domain/src/grounding/mod.rs):
- [`types.rs`](crates/agent-domain/src/grounding/types.rs): `EvidenceItem`, `CandidateReference`, `VerificationMatchPolicy` (`min_title_similarity = 0.80`, `max_published_year`), `VerifiedEvidenceEntry`, `RejectedCandidate`, `GroundingPolicy` (`min_coverage_ratio = 0.80`, `max_unverified_refs = 0`, `require_non_empty_registry = false`), `GroundingAuditReport`.
- [`matcher.rs`](crates/agent-domain/src/grounding/matcher.rs):
  - `normalized_levenshtein_similarity(a, b)`: chuẩn hóa chữ thường + gộp khoảng trắng, tính khoảng cách chỉnh sửa theo ký tự Unicode.
  - `extract_reference_keys(text)`: bộ phân tích không dùng regex trích xuất khóa từ cú pháp Pandoc/Markdown (`[@key]`, `[@k1; @k2]`), cú pháp doanh nghiệp (`[ref:key]`), và LaTeX (`\cite{...}`, `\citep[...]{...}`, `\citet{...}`, `\parencite{...}`, `\textcite{...}`).
- [`registry.rs`](crates/agent-domain/src/grounding/registry.rs):
  - `EvidenceRegistry::verify_candidates`: đối chiếu ứng viên với catalog chuẩn theo `min_title_similarity` và loại bỏ tài liệu vượt quá mốc thời gian `max_published_year`.
  - `EvidenceRegistry::audit_artifact`: phân tách khóa đã xác minh / chưa xác minh, tính `coverage_ratio`, và từ chối nếu xuất hiện trích dẫn ảo vượt `max_unverified_refs` hoặc độ phủ thấp hơn `min_coverage_ratio`.

### 4.3. Trụ cột 3 — Wave-Parallel Fork/Join DAG & Runtime JSON Contract (`agent-runtime::workflow_dag`)

- **Wave-Parallel Orchestrator** ([`crates/agent-runtime/src/workflow_dag/orchestrator.rs`](crates/agent-runtime/src/workflow_dag/orchestrator.rs)):
  - Thêm `with_engine(name, engine)` và `with_max_parallelism(max_parallelism)` (mặc định `DEFAULT_MAX_PARALLELISM = 4`).
  - Ở mỗi đợt (wave) của thuật toán sắp xếp topo, các node có `in_degree == 0` được gom thành wave, sắp xếp theo ID để đảm bảo tính xác định, chia chunk theo `max_parallelism` và thực thi đồng thời bằng `futures::future::join_all` trên snapshot `context_state` bất biến trong wave, sau đó hợp nhất timeline và mở khóa các node kế tiếp.
  - Bổ sung kiểm tra `dry_run` cho `refinementNode` (kiểm tra resolve cả `critic_engine` và `refiner_engine`) và `groundingGateNode` (`min_coverage_ratio` phải nằm trong `[0.0, 1.0]`).
  - **Bảo toàn `trigger_payload`**: Khi node `triggerNode` mang `id == "trigger"`, output của `triggerNode` được trộn (merge) bằng `entry(k).or_insert(...)` thay vì ghi đè `context_state["trigger"]`, đồng thời lưu bản gốc tại `context_state["trigger_payload"]` để các node phía sau (`groundingGateNode`, `refinementNode`) không bị mất `artifact`, `evidence_registry` hay `catalog`/`candidates`.
- **Runtime Output Contract** ([`crates/agent-runtime/src/workflow_dag/contract.rs`](crates/agent-runtime/src/workflow_dag/contract.rs)):
  - `enforce_runtime_output_contract`: khi node hoàn tất với `outputContract = WorkflowPortType::JsonObject { required_keys }` (và `required_keys` khác rỗng), kiểm tra các khóa bắt buộc trong `node_output`, `data`, `parsed_json`, hoặc parse JSON từ `stdout` (hỗ trợ Markdown fence) rồi điền vào `node_output["parsed_json"]`. Thiếu khóa hoặc JSON lỗi sẽ chuyển trạng thái node sang `failed` với lỗi `RuntimeContractViolation` và tự động `skipped` các nhánh phụ thuộc.
- **Node thực thi chuyên biệt** ([`paper_orchestra.rs`](crates/agent-runtime/src/workflow_dag/node_executor/paper_orchestra.rs), [`paper_orchestra_ctx.rs`](crates/agent-runtime/src/workflow_dag/node_executor/paper_orchestra_ctx.rs), [`node_executor/mod.rs`](crates/agent-runtime/src/workflow_dag/node_executor/mod.rs), [`types.rs`](crates/agent-runtime/src/workflow_dag/types.rs)):
  - Hỗ trợ `refinementNode` (`monotonicRefinementNode`) và `groundingGateNode` (`evidenceGateNode`), cùng các builder `WorkflowNode::refinement_loop` và `WorkflowNode::grounding_gate`.
  - Hỗ trợ đọc `EvidenceRegistry` dựng sẵn (`evidence_registry`) hoặc xác minh động ngay tại runtime từ `catalog` + `candidates` + `match_policy`.

### 4.4. Trụ cột 4 — Template 5 giai đoạn, SDK Prelude & CLI

- **Template 5 giai đoạn** ([`crates/agent-runtime/src/workflow_dag/templates.rs`](crates/agent-runtime/src/workflow_dag/templates.rs)):
  - `WorkflowDefinition::orchestrated_synthesis(OrchestratedSynthesisConfig)` tạo sẵn đồ thị `trigger -> outline (JsonObject) -> [parallel_branches...] -> synthesize -> [grounding_gate] -> refine`.
- **Re-exports & SDK Prelude**:
  - [`crates/agent-domain/src/lib.rs`](crates/agent-domain/src/lib.rs)
  - [`crates/agent-runtime/src/lib.rs`](crates/agent-runtime/src/lib.rs) (chỉ xuất kiểu của runtime, giữ sạch ràng buộc `#![deny(ambiguous_glob_reexports)]` trong `lint_rules_test`)
  - [`crates/agent-core/src/lib.rs`](crates/agent-core/src/lib.rs) (`agent_core::prelude::*`)
- **CLI Flag**:
  - [`crates/agent-cli/src/cli.rs`](crates/agent-cli/src/cli.rs), [`crates/agent-cli/src/commands/mod.rs`](crates/agent-cli/src/commands/mod.rs), [`crates/agent-cli/src/commands/workflow.rs`](crates/agent-cli/src/commands/workflow.rs): bổ sung `--max-parallelism <N>` (mặc định `4`) cho `agent-ctl run-workflow`.

---

## 5. Hướng dẫn sử dụng

### 5.1. Rust SDK (`EvidenceRegistry`, `MonotonicRefinementEngine`, & `orchestrated_synthesis`)
```rust
use agent_core::prelude::*;
use std::sync::Arc;

// 1. Khởi tạo template 5 giai đoạn chuẩn PaperOrchestra
let config = OrchestratedSynthesisConfig::default();
let workflow = WorkflowDefinition::orchestrated_synthesis(config);

// 2. Chạy song song tối đa 4 nhánh độc lập mỗi wave
let orchestrator = WorkflowOrchestrator::new(".", "personas").with_max_parallelism(4);
let report = orchestrator
    .execute_workflow(
        &workflow,
        Some(serde_json::json!({
            "idea": "Architecture notes and benchmark logs",
            "evidence_registry": EvidenceRegistry::from_verified_items(vec![
                EvidenceItem::new("ev1", "Baseline Benchmark Report")
            ])
        })),
        "sdk-caller",
    )
    .await?;
```

### 5.2. Định nghĩa Workflow DAG JSON (`catalog.json`)
```json
{
  "id": "paper-orchestra-synthesis",
  "name": "Orchestrated Synthesis",
  "nodes": [
    { "id": "trigger", "type": "triggerNode", "data": {} },
    {
      "id": "outline",
      "type": "agentNode",
      "data": {
        "outputContract": { "json_object": { "required_keys": ["sections", "research_hints"] } }
      }
    },
    { "id": "branch_evidence", "type": "agentNode", "data": { "role": "Evidence Researcher" } },
    { "id": "branch_metrics", "type": "agentNode", "data": { "role": "Quantitative Analyst" } },
    { "id": "synthesize", "type": "agentNode", "data": { "role": "Technical Synthesizer" } },
    {
      "id": "grounding_gate",
      "type": "groundingGateNode",
      "data": {
        "sourceNode": "synthesize",
        "groundingPolicy": { "min_coverage_ratio": 0.80, "max_unverified_refs": 0 }
      }
    },
    {
      "id": "refine",
      "type": "refinementNode",
      "data": {
        "sourceNode": "synthesize",
        "rubricAxes": ["soundness", "clarity", "completeness"],
        "refinementPolicy": { "max_rounds": 3, "reviewers_per_round": 3, "halt_on_regression": true }
      }
    }
  ],
  "edges": [
    { "id": "e1", "source": "trigger", "target": "outline" },
    { "id": "e2", "source": "outline", "target": "branch_evidence" },
    { "id": "e3", "source": "outline", "target": "branch_metrics" },
    { "id": "e4", "source": "branch_evidence", "target": "synthesize" },
    { "id": "e5", "source": "branch_metrics", "target": "synthesize" },
    { "id": "e6", "source": "synthesize", "target": "grounding_gate" },
    { "id": "e7", "source": "grounding_gate", "target": "refine" }
  ]
}
```

### 5.3. CLI (`agent-ctl run-workflow`)
```bash
agent-ctl run-workflow \
  --workflow-id paper-orchestra-synthesis \
  --catalog-path workflows/catalog.json \
  --workspace . \
  --max-parallelism 4
```

---

## 6. Nhật ký kiểm chứng (`2026-11-21`)

### 6.1. Bộ kiểm thử mới bổ sung
- [`crates/agent-domain/tests/refinement_tests.rs`](crates/agent-domain/tests/refinement_tests.rs): parse rubric JSON với Markdown fence/alias, gộp `PanelRubricScore`, và toàn bộ nhánh của `evaluate_monotonic_gate`.
- [`crates/agent-domain/tests/grounding_tests.rs`](crates/agent-domain/tests/grounding_tests.rs): Levenshtein Unicode, trích xuất `[@k1; @k2]` / `[ref:key]` / `\cite{...}`, temporal cutoff `max_published_year`, chống trích dẫn ảo và ngưỡng coverage.
- [`crates/agent-runtime/tests/paper_orchestra_pipeline_tests.rs`](crates/agent-runtime/tests/paper_orchestra_pipeline_tests.rs): chứng minh đồng thời wave-parallel bằng `tokio::sync::Barrier`, kiểm tra runtime `JsonObject` contract, `groundingGateNode`, rollback của `refinementNode`, và pipeline 5 giai đoạn E2E.

### 6.2. Kết quả chạy sau chỉnh sửa mã nguồn cuối (`--offline`)
- **`cargo clippy --no-deps --offline -- -D warnings`**:
  - `agent-domain` (`--lib`, `refinement_tests`, `grounding_tests`): **0 lỗi, 0 cảnh báo**.
  - `agent-runtime` (`--lib`, `paper_orchestra_pipeline_tests`, `lint_rules_test`): **0 lỗi, 0 cảnh báo**.
  - `agent-core`, `agent-cli` (`--lib --bins`): **0 lỗi, 0 cảnh báo**.
- **`cargo test --offline`**:
  - `agent-domain`: **125 passed, 0 failed** (gồm 45 unit tests, 3 `refinement_tests`, 4 `grounding_tests` và các suite chaos/audit/provenance/redact/roster/reproduction).
  - `agent-runtime --lib`: **223 passed, 0 failed** (gồm 3 unit tests trong `refinement/tests.rs` và toàn bộ `workflow_dag/tests/`).
  - `agent-runtime` integration tests đã chạy lại: `paper_orchestra_pipeline_tests` (**5 passed**), `regressions` (**7 passed**), `dag_visualization_tests` (**2 passed**), `capability_benchmark_tests` (**1 passed**) — tổng **15 passed, 0 failed**.
  - `agent-core`: **18 passed, 0 failed** (`core_chaos_tests`) + **1 passed** doctest.
  - `agent-cli --lib`: **13 passed, 0 failed**.

> **Ghi chú tách bạch các vấn đề có sẵn ngoài phạm vi:**
> - `cargo clippy --workspace` hiện báo lỗi lint trên mã nguồn có sẵn chưa chỉnh sửa tại `crates/agent-memory/src/skills/registry.rs` (`clippy::blocks_in_conditions`) và `crates/agent-runtime/tests/ooda_loop_guard_tests.rs` (`clippy::field_reassign_with_default`).
> - Trong lần chạy `lint_rules_test` (trước bản vá `trigger_payload`), 29/30 test pass (bao gồm `test_unambiguous_public_api_exports` và `wildcard_export_validation`), riêng `test_topic_07a09e_root_cause_eliminated_for_task_service` fail do thay đổi chưa commit sẵn ở `ooda/decomposition.rs`.

---

## 7. Giới hạn hiện tại & Hướng mở rộng tiếp theo

1. **Kết hợp Model Routing theo vai trò DAG**: Hiện `WorkflowOrchestrator` cho phép ghim `engine`/`model` (và `critic_engine`/`refiner_engine`) tường minh trên từng node; bước tiếp theo có thể nối `ModelRouter` (được mô tả trong [MODEL_ROUTING.md](MODEL_ROUTING.md)) vào `execute_agent_node` và `execute_refinement_node` để tự chọn model rẻ cho khâu tóm tắt/chấm nháp và model mạnh cho khâu outline/critic.
2. **REST API cho Workflow Synthesis & Refinement**: `agent-server` hiện phục vụ task OODA bất đồng bộ; có thể bổ sung endpoint chạy template `orchestrated_synthesis` và stream event `refinement.round.*` qua WebSocket `/api/v1/ws`.
3. **Tích hợp nguồn bên ngoài qua MCP**: Khi cần áp dụng cho bài toán nghiên cứu học thuật hoặc trực quan hóa dữ liệu chuyên sâu (Semantic Scholar, vẽ biểu đồ matplotlib, biên dịch PDF), có thể gắn dưới dạng MCP server qua `McpToolGateway` hoặc `toolNode` mà không làm phình lõi runtime.
