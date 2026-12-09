use crate::backend::DesktopBackend;
use crate::messages::BackendCommand;
use crate::state::UiState;
use crate::ui::components::{
    code_frame, danger_button, empty_state, inset_frame, page_header, primary_button,
    section_frame, soft_badge, status_tone, subtab_button,
};
use eframe::egui::{self, RichText};

pub fn render(ui: &mut egui::Ui, state: &mut UiState, backend: &DesktopBackend) {
    let p = state.palette.clone();
    page_header(
        ui,
        &p,
        "Trí nhớ, Bài học & Scratchpad",
        "Quản lý vòng đời Episode/Procedure trong MemoryService, MEMORY.md bền vững và tìm kiếm FTS.",
    );
    ui.add_space(6.0);

    section_frame(&p).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Project:").color(p.text_secondary));
            ui.add(egui::TextEdit::singleline(&mut state.mem_project).desired_width(115.0));
            ui.label(RichText::new("Persona:").color(p.text_secondary));
            ui.add(egui::TextEdit::singleline(&mut state.mem_persona).desired_width(115.0));
            ui.label(RichText::new("Tìm kiếm FTS:").color(p.text_secondary));
            ui.add(egui::TextEdit::singleline(&mut state.mem_query).hint_text("từ khóa truy xuất...").desired_width(190.0));
            if primary_button(ui, &p, "Tải & Tìm kiếm", true).clicked() {
                backend.send(BackendCommand::RefreshMemory {
                    project: state.mem_project.clone(),
                    persona: state.mem_persona.clone(),
                    query: state.mem_query.clone(),
                });
            }
        });
    });

    ui.add_space(8.0);
    ui.columns(2, |cols| {
        section_frame(&p).show(&mut cols[0], |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Bản ghi MemoryService").strong().color(p.foreground));
                soft_badge(ui, &state.mem_records.len().to_string(), p.accent, p.accent_soft);
            });
            egui::CollapsingHeader::new(RichText::new("Ghi Episode / Đề xuất Lesson mới").strong().color(p.accent))
                .default_open(false)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut state.mem_episode_task).hint_text("task_id").desired_width(125.0));
                        ui.checkbox(&mut state.mem_episode_verified, "Verified");
                        if primary_button(ui, &p, "Ghi Episode", !state.mem_episode_content.trim().is_empty()).clicked() {
                            backend.send(BackendCommand::RecordEpisode {
                                project: state.mem_project.clone(),
                                persona: state.mem_persona.clone(),
                                task_id: state.mem_episode_task.clone(),
                                content: state.mem_episode_content.clone(),
                                verified: state.mem_episode_verified,
                            });
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut state.mem_episode_content).hint_text("Nội dung episode").desired_width(f32::INFINITY));
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut state.mem_prop_episode_id).hint_text("episode_id").desired_width(155.0));
                        ui.add(egui::TextEdit::singleline(&mut state.mem_prop_conditions).hint_text("Điều kiện áp dụng").desired_width(155.0));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut state.mem_prop_content).hint_text("Nội dung lesson đề xuất").desired_width(240.0));
                        if ui.button("Đề xuất").clicked() && !state.mem_prop_content.trim().is_empty() {
                            backend.send(BackendCommand::ProposeLesson {
                                project: state.mem_project.clone(),
                                persona: state.mem_persona.clone(),
                                episode_id: state.mem_prop_episode_id.clone(),
                                content: state.mem_prop_content.clone(),
                                conditions: state.mem_prop_conditions.clone(),
                            });
                        }
                    });
                });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("mem_records_scroll").max_height(320.0).show(ui, |ui| {
                for rec in &state.mem_records {
                    let (fg, bg) = status_tone(&p, &rec.status);
                    inset_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            soft_badge(ui, &rec.kind, p.info, p.info_soft);
                            soft_badge(ui, &rec.status, fg, bg);
                            ui.label(RichText::new(&rec.id[..rec.id.len().min(8)]).monospace().size(11.0).color(p.muted));
                            if rec.kind == "episode" && ui.small_button("Episode->ID").clicked() {
                                state.mem_prop_episode_id = rec.id.clone();
                            }
                            if rec.status == "candidate" && ui.small_button("Activate").clicked() {
                                backend.send(BackendCommand::MemoryLifecycleOp { project: state.mem_project.clone(), persona: state.mem_persona.clone(), id: rec.id.clone(), action: "activate".into() });
                            }
                            if rec.status == "active" && rec.kind == "procedure" && ui.small_button("Publish").clicked() {
                                backend.send(BackendCommand::MemoryLifecycleOp { project: state.mem_project.clone(), persona: state.mem_persona.clone(), id: rec.id.clone(), action: "publish".into() });
                            }
                            if danger_button(ui, &p, "Xóa").clicked() {
                                backend.send(BackendCommand::MemoryLifecycleOp { project: state.mem_project.clone(), persona: state.mem_persona.clone(), id: rec.id.clone(), action: "delete".into() });
                            }
                        });
                        ui.label(RichText::new(&rec.content).size(12.0).color(p.foreground));
                    });
                    ui.add_space(4.0);
                }
                if state.mem_records.is_empty() {
                    empty_state(ui, &p, "Chưa có bản ghi MemoryService", "Ghi Episode mới hoặc nhấn Tải & Tìm kiếm.");
                }
            });
        });

        section_frame(&p).show(&mut cols[1], |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Durable Memory & Scratchpad").strong().color(p.foreground));
                soft_badge(ui, &format!("Structured: {}", state.mem_structured.len()), p.info, p.info_soft);
                soft_badge(ui, &format!("Harness: {}", state.mem_harness.len()), p.accent, p.accent_soft);
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.mem_durable_input).hint_text("Bài học mới -> MEMORY.md").desired_width(240.0));
                if primary_button(ui, &p, "Lưu Bài học", !state.mem_durable_input.trim().is_empty()).clicked() {
                    backend.send(BackendCommand::SaveDurableLesson { lesson: state.mem_durable_input.clone(), scratchpad_append: None });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut state.mem_scratch_input).hint_text("Ghi chú nhanh -> scratchpad.md").desired_width(240.0));
                if ui.button("Ghi Scratchpad").clicked() && !state.mem_scratch_input.trim().is_empty() {
                    backend.send(BackendCommand::SaveDurableLesson { lesson: String::new(), scratchpad_append: Some(state.mem_scratch_input.clone()) });
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (idx, lbl) in [(0, "MEMORY.md"), (1, "scratchpad.md"), (2, "Truy xuất FTS")] {
                    if subtab_button(ui, &p, state.memory_right_subtab == idx, lbl) {
                        state.memory_right_subtab = idx;
                    }
                }
            });
            ui.add_space(4.0);
            code_frame(&p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("mem_files_scroll").max_height(265.0).show(ui, |ui| {
                    let body = match state.memory_right_subtab {
                        1 => &state.mem_scratchpad,
                        2 => &state.mem_retrieved_text,
                        _ => &state.mem_durable_md,
                    };
                    if body.trim().is_empty() {
                        ui.label(RichText::new("(Trống — hãy ghi dữ liệu hoặc chạy truy xuất FTS)").color(p.muted));
                    } else {
                        ui.label(RichText::new(body).monospace().size(11.5).color(p.foreground));
                    }
                });
            });
        });
    });
}