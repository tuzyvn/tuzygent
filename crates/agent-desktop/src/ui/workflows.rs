use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, draw_dag_canvas, page_header, primary_button, secondary_button, section_frame,
    soft_badge, status_dot, subtab_button,
};
use eframe::egui::{self, CornerRadius, Margin, Rect, RichText, Sense, Vec2};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    page_header(
        ui,
        &p,
        "Workflow DAG & PaperOrchestra",
        "Thiết kế pipeline multi-agent theo đồ thị có hướng, kiểm định Grounding & Monotonic Refinement.",
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if subtab_button(ui, &p, state.workflow_subtab == 0, "DAG Studio & Orchestrator") {
            state.workflow_subtab = 0;
        }
        if state.show_dev_tools {
            if subtab_button(ui, &p, state.workflow_subtab == 1, "Grounding Gate Lab") {
                state.workflow_subtab = 1;
            }
            if subtab_button(ui, &p, state.workflow_subtab == 2, "Monotonic Refinement Lab") {
                state.workflow_subtab = 2;
            }
        } else {
            if state.workflow_subtab != 0 {
                state.workflow_subtab = 0;
            }
            if ui.small_button("Mở Grounding / Refinement Labs").clicked() {
                state.show_dev_tools = true;
                state.workflow_subtab = 1;
            }
        }
    });
    ui.add_space(8.0);

    match state.workflow_subtab {
        1 => render_grounding_lab(ui, state, backend),
        2 => render_refinement_lab(ui, state, backend),
        _ => render_dag_studio(ui, state, backend),
    }
}

fn render_dag_studio(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Sinh mẫu PaperOrchestra 5-Stage:").strong().color(p.accent));
            ui.label("Tên:");
            ui.add(egui::TextEdit::singleline(&mut state.paper_name).desired_width(185.0));
            ui.label("Rounds:");
            ui.add(egui::DragValue::new(&mut state.paper_max_rounds).range(1..=10));
            ui.label("Min Delta:");
            ui.add(egui::DragValue::new(&mut state.paper_min_delta).speed(0.01).range(0.0..=1.0));
            if primary_button(ui, &p, "Sinh Pipeline DAG", true).clicked() {
                backend.send(BackendCommand::WorkflowBuildPaperOrchestra {
                    name: state.paper_name.clone(),
                    goal: state.paper_goal.clone(),
                    max_rounds: state.paper_max_rounds,
                    min_delta: state.paper_min_delta,
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Goal Prompt:");
            ui.add(egui::TextEdit::singleline(&mut state.paper_goal).desired_width(470.0));
            ui.label("Max Parallel:");
            ui.add(egui::DragValue::new(&mut state.workflow_max_parallel).range(1..=16));
        });
    });

    ui.add_space(8.0);
    if let Some(def) = &state.workflow_parsed {
        section_frame(&p).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Sơ đồ DAG: {} ({} nodes, {} edges)", def.name, def.nodes.len(), def.edges.len()))
                        .strong()
                        .color(p.foreground),
                );
                if secondary_button(ui, &p, "Dry-Run & Kiểm tra hợp lệ").clicked() {
                    backend.send(BackendCommand::WorkflowDryRun { json: state.workflow_json.clone() });
                }
                if primary_button(ui, &p, "Chạy Wave-Parallel DAG ▶", true).clicked() {
                    backend.send(BackendCommand::WorkflowRun {
                        json: state.workflow_json.clone(),
                        max_parallel: state.workflow_max_parallel,
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (lbl, col) in [
                    ("Trigger", p.info),
                    ("Grounding", p.success),
                    ("Refinement", p.accent),
                    ("Tool", p.warning),
                    ("Agent", p.text_secondary),
                ] {
                    status_dot(ui, col);
                    ui.label(RichText::new(lbl).size(11.5).color(p.muted));
                }
            });
            draw_dag_canvas(ui, &p, def);
        });
    }

    ui.add_space(8.0);
    ui.columns(2, |cols| {
        section_frame(&p).show(&mut cols[0], |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("WorkflowDefinition JSON").strong().color(p.foreground));
                if secondary_button(ui, &p, "Parse JSON").clicked() {
                    match serde_json::from_str::<agent_runtime::WorkflowDefinition>(&state.workflow_json) {
                        Ok(d) => state.workflow_parsed = Some(d),
                        Err(e) => state.status_banner = Some((false, format!("Parse JSON lỗi: {e}"))),
                    }
                }
                if ui.small_button("Sao chép").clicked() {
                    ui.ctx().copy_text(state.workflow_json.clone());
                }
            });
            egui::ScrollArea::vertical().id_salt("wf_json_scroll").max_height(210.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.workflow_json).code_editor().desired_rows(11).desired_width(f32::INFINITY));
            });
        });

        section_frame(&p).show(&mut cols[1], |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Báo cáo Dry-Run & Execution").strong().color(p.foreground));
                if !state.workflow_run_json.is_empty() && ui.small_button("Sao chép Output").clicked() {
                    ui.ctx().copy_text(state.workflow_run_json.clone());
                }
            });
            if let Some(dry) = &state.workflow_dry_run {
                ui.horizontal_wrapped(|ui| {
                    soft_badge(
                        ui,
                        if dry.valid { "VALID DAG" } else { "INVALID DAG" },
                        if dry.valid { p.success } else { p.danger },
                        if dry.valid { p.success_soft } else { p.danger_soft },
                    );
                    for node_id in &dry.execution_order {
                        soft_badge(ui, node_id, p.info, p.info_soft);
                    }
                });
                for w in &dry.warnings {
                    ui.label(RichText::new(format!("! {w}")).size(11.5).color(p.warning));
                }
                for e in &dry.errors {
                    ui.label(RichText::new(format!("x {e}")).size(11.5).color(p.danger));
                }
            }
            egui::ScrollArea::vertical().id_salt("wf_run_res_scroll").max_height(160.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.workflow_run_json).code_editor().desired_rows(8).desired_width(f32::INFINITY));
            });
        });
    });
}

fn render_grounding_lab(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.label(RichText::new("Kiểm chứng Grounding Gate (Chống bịa trích dẫn)").strong().color(p.accent));
        ui.label("Nội dung cần kiểm tra (dùng [@key], [ref:key], hoặc \\cite{key}):");
        ui.add(egui::TextEdit::multiline(&mut state.grounding_content).desired_rows(4).desired_width(f32::INFINITY));
        ui.label("Danh mục chứng cứ xác thực (mỗi dòng: id | tiêu đề | năm):");
        ui.add(egui::TextEdit::multiline(&mut state.grounding_evidence).desired_rows(4).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        if primary_button(ui, &p, "Chạy Grounding Audit", true).clicked() {
            backend.send(BackendCommand::RunGroundingCheck {
                content: state.grounding_content.clone(),
                evidence_raw: state.grounding_evidence.clone(),
            });
        }
        if let Some(res) = &state.grounding_result {
            ui.add_space(6.0);
            let (fg, bg) = if res.passed { (p.success, p.success_soft) } else { (p.danger, p.danger_soft) };
            egui::Frame::NONE
                .fill(bg)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        soft_badge(ui, if res.passed { "PASSED" } else { "BLOCKED" }, fg, p.surface);
                        ui.label(
                            RichText::new(format!(
                                "Verified: {} / {}  ·  Unverified: {:?}",
                                res.verified_count, res.total_candidates, res.unverified_refs
                            ))
                            .strong()
                            .color(fg),
                        );
                    });
                });
            ui.add_space(6.0);
            code_frame(&p).show(ui, |ui| {
                ui.label(RichText::new(&res.report_json).monospace().size(11.5).color(p.text_secondary));
            });
        }
    });
}

fn render_refinement_lab(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    section_frame(&p).show(ui, |ui| {
        ui.label(RichText::new("Bộ kiểm định Monotonic Refinement Gate").strong().color(p.accent));
        ui.horizontal_wrapped(|ui| {
            ui.label("Điểm vòng 1 (Best):");
            ui.add(egui::DragValue::new(&mut state.refine_r1).speed(0.01).range(0.0..=1.0));
            ui.label("Điểm vòng 2 (Candidate):");
            ui.add(egui::DragValue::new(&mut state.refine_r2).speed(0.01).range(0.0..=1.0));
            ui.label("Min delta:");
            ui.add(egui::DragValue::new(&mut state.refine_min_delta).speed(0.005).range(0.0..=0.5));
            ui.label("Max rounds:");
            ui.add(egui::DragValue::new(&mut state.refine_max_rounds).range(1..=10));
            if primary_button(ui, &p, "Đánh giá Monotonic Gate", true).clicked() {
                backend.send(BackendCommand::RunRefinementGate {
                    round1_score: state.refine_r1,
                    round2_score: state.refine_r2,
                    min_delta: state.refine_min_delta,
                    max_rounds: state.refine_max_rounds,
                });
            }
        });
        ui.add_space(6.0);
        for (lbl, score, col) in [("Vòng 1", state.refine_r1, p.info), ("Vòng 2", state.refine_r2, p.accent)] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{lbl}: {:.2}", score)).size(12.0).color(p.text_secondary));
                let (r, _) = ui.allocate_exact_size(Vec2::new(260.0, 10.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(5), p.surface_elevated);
                let fill_w = (score.clamp(0.0, 1.0) as f32) * r.width();
                ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(fill_w, r.height())), CornerRadius::same(5), col);
            });
        }
        if let Some(res) = &state.refine_result {
            ui.add_space(6.0);
            let (fg, bg) = if res.accepted { (p.success, p.success_soft) } else { (p.danger, p.danger_soft) };
            egui::Frame::NONE
                .fill(bg)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        soft_badge(ui, if res.accepted { "ACCEPT" } else { "REVERT" }, fg, p.surface);
                        ui.label(RichText::new(format!("Delta: {:+.4} | {}", res.score_delta, res.reason)).strong().color(fg));
                    });
                });
            ui.add_space(6.0);
            code_frame(&p).show(ui, |ui| {
                ui.label(RichText::new(&res.report_json).monospace().size(11.5).color(p.text_secondary));
            });
        }
    });
}